"""Generated-only Linux mount-namespace study; no product state is admitted."""
import argparse
import errno
import fcntl
import socket
import signal
import struct
import hashlib
import json
import os
from pathlib import Path
import platform
import stat
import subprocess
import sys
import tempfile
import prior_reader as study


def digest_fd(fd):
    os.lseek(fd, 0, os.SEEK_SET)
    digest = hashlib.sha256()
    while True:
        block = os.read(fd, 65536)
        if not block: return digest.hexdigest()
        digest.update(block)


def mounted_exact(path):
    # Paths created here are generated under RUNNER_TEMP. Kernel mountinfo uses
    # octal escapes for whitespace and backslashes.
    target = os.fsencode(path)
    for line in Path("/proc/self/mountinfo").read_bytes().splitlines():
        fields = line.split()
        if len(fields) < 7: continue
        encoded = fields[4]
        for escape, value in ((b"\\040", b" "), (b"\\011", b"\t"), (b"\\012", b"\n"), (b"\\134", b"\\")):
            encoded = encoded.replace(escape, value)
        if encoded == target: return True
    return False


def validate_generated(root):
    info = root.lstat()
    if (not root.name.startswith("reader-mount-") or not stat.S_ISDIR(info.st_mode)
            or stat.S_ISLNK(info.st_mode) or info.st_uid != os.geteuid()
            or stat.S_IMODE(info.st_mode) & 0o077 or any(root.iterdir())):
        raise ValueError("generated root unavailable")
    return info


def sealed_image(data):
    if not hasattr(os, "memfd_create"):
        raise ValueError("sealed executable unavailable")
    fd = os.memfd_create("generated-prior-reader", os.MFD_CLOEXEC | os.MFD_ALLOW_SEALING)
    try:
        view = memoryview(data)
        while view:
            count = os.write(fd, view)
            if count <= 0: raise ValueError("sealed executable write")
            view = view[count:]
        seals = fcntl.F_SEAL_SEAL | fcntl.F_SEAL_SHRINK | fcntl.F_SEAL_GROW | fcntl.F_SEAL_WRITE
        fcntl.fcntl(fd, fcntl.F_ADD_SEALS, seals)
        if fcntl.fcntl(fd, fcntl.F_GET_SEALS) & seals != seals:
            raise ValueError("sealed executable unavailable")
        return fd
    except BaseException:
        os.close(fd)
        raise


def verify_capability(control_fd, expected_parent):
    if control_fd is None or expected_parent is None or expected_parent <= 1:
        raise ValueError("private parent capability unavailable")
    channel = socket.socket(fileno=control_fd)
    try:
        peer_pid, _, _ = struct.unpack("3i", channel.getsockopt(socket.SOL_SOCKET, socket.SO_PEERCRED, struct.calcsize("3i")))
        if peer_pid != expected_parent or channel.recv(1) != b"R":
            raise ValueError("private parent capability unavailable")
    finally:
        channel.close()


def child(root, root_fd, control_fd, expected_parent, fd, source, expected_digest, parent_namespace):
    verify_capability(control_fd, expected_parent)
    if os.stat("/proc/self/ns/mnt").st_ino == parent_namespace:
        raise ValueError("mount namespace unchanged")
    before = validate_generated(root)
    held_root = os.fstat(root_fd)
    if (held_root.st_dev, held_root.st_ino) != (before.st_dev, before.st_ino):
        raise ValueError("generated root capability")
    mounted = subprocess.run(["/usr/bin/mount", "--bind", str(root), str(root)], capture_output=True, check=False, timeout=10)
    if mounted.returncode or not mounted_exact(root): raise ValueError("private mount unavailable")
    held = os.open(root, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW | os.O_CLOEXEC)
    try:
        identity = os.fstat(held)
        if (identity.st_dev, identity.st_ino) != (before.st_dev, before.st_ino): raise ValueError("root identity")
        moved = root.with_name(root.name + "-moved")
        if moved.exists(): raise ValueError("generated sibling collision")
        try:
            root.rename(moved)
        except OSError as error:
            if error.errno != errno.EBUSY: raise ValueError("mount rename refusal unavailable") from None
        else:
            raise ValueError("mount rename unexpectedly succeeded")
        def invoke_fd(_reader, workspace, action):
            return subprocess.run([f"/proc/self/fd/{fd}", str(workspace), action], pass_fds=(fd,),
                                  stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=30, check=False)
        results = study.run(None, root, snapshotter=study.snapshot_held_posix, invoker=invoke_fd)
        after = root.lstat()
        final = os.fstat(held)
        retained = os.fstat(root_fd)
        if (after.st_dev, after.st_ino) != (identity.st_dev, identity.st_ino) or (final.st_dev, final.st_ino) != (identity.st_dev, identity.st_ino) or (retained.st_dev, retained.st_ino) != (identity.st_dev, identity.st_ino):
            raise ValueError("root changed")
        if digest_fd(fd) != expected_digest: raise ValueError("reader changed")
        print(json.dumps({"declaredSource":source, "sourceBinding":"external-build-workflow", "binarySha256":expected_digest,
                          "platform":"linux", "architecture":platform.machine(), "rootFence":"private-bind-mount", "results":results}))
    finally:
        os.close(held)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--scratch", type=Path, required=True)
    parser.add_argument("--reader", type=Path, required=True)
    parser.add_argument("--source", choices=study.READERS, required=True)
    parser.add_argument("--sha256", required=True)
    parser.add_argument("--child", action="store_true", help=argparse.SUPPRESS)
    parser.add_argument("--fd", type=int, help=argparse.SUPPRESS)
    parser.add_argument("--parent-namespace", type=int, help=argparse.SUPPRESS)
    parser.add_argument("--root-fd", type=int, help=argparse.SUPPRESS)
    parser.add_argument("--control-fd", type=int, help=argparse.SUPPRESS)
    parser.add_argument("--parent-pid", type=int, help=argparse.SUPPRESS)
    args = parser.parse_args()
    if sys.platform != "linux" or not args.scratch.is_absolute() or not args.scratch.is_dir() or not args.reader.is_absolute():
        raise ValueError("isolated Linux fixture required")
    if args.child:
        if args.fd is None or args.root_fd is None or args.parent_namespace is None: raise ValueError("missing private invocation")
        child(args.scratch, args.root_fd, args.control_fd, args.parent_pid, args.fd, args.source, args.sha256, args.parent_namespace)
        return
    fd = os.open(args.reader, os.O_RDONLY | os.O_NOFOLLOW | os.O_CLOEXEC)
    try:
        info = os.fstat(fd)
        if not stat.S_ISREG(info.st_mode) or info.st_nlink != 1 or not 64 <= info.st_size <= 64 * 1024 * 1024:
            raise ValueError("reader image unavailable")
        image = bytearray()
        while len(image) < info.st_size:
            chunk = os.read(fd, min(65536, info.st_size-len(image)))
            if not chunk: raise ValueError("reader image truncated")
            image.extend(chunk)
        if hashlib.sha256(image).hexdigest() != args.sha256: raise ValueError("reader digest mismatch")
        study.admit_binary(image, "linux", platform.machine())
        sealed = sealed_image(image)
        root = Path(tempfile.mkdtemp(prefix="reader-mount-", dir=args.scratch))
        root_fd = os.open(root, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW | os.O_CLOEXEC)
        control, peer = socket.socketpair()
        try:
            parent_namespace = os.stat("/proc/self/ns/mnt").st_ino
            command = ["/usr/bin/unshare", "--user", "--map-root-user", "--mount", "--fork", "--propagation", "private",
                       sys.executable, str(Path(__file__).resolve()), "--child", "--scratch", str(root), "--reader", str(args.reader),
                       "--source", args.source, "--sha256", args.sha256, "--fd", str(sealed), "--root-fd", str(root_fd),
                       "--control-fd", str(peer.fileno()), "--parent-pid", str(os.getpid()), "--parent-namespace", str(parent_namespace)]
            process = subprocess.Popen(command, pass_fds=(sealed, root_fd, peer.fileno()), stdout=subprocess.PIPE, stderr=subprocess.PIPE, start_new_session=True)
            peer.close()
            try:
                control.sendall(b"R")
                stdout, _ = process.communicate(timeout=240)
            except BaseException:
                try: os.killpg(process.pid, signal.SIGKILL)
                except ProcessLookupError: pass
                process.communicate()
                raise
            if process.returncode != 0: raise RuntimeError("generated study unavailable; fixture retained")
            print(stdout.decode("utf-8").strip())
        finally:
            control.close(); peer.close(); os.close(root_fd); os.close(sealed)
    finally:
        os.close(fd)


if __name__ == "__main__":
    main()
