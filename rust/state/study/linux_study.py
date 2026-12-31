"""Generated-only Linux mount-namespace study; no product state is admitted."""
import argparse
import errno
import fcntl
import signal
import select
import secrets
import time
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


def create_generated(scratch, scratch_fd):
    held = os.fstat(scratch_fd)
    named = scratch.lstat()
    if (not stat.S_ISDIR(named.st_mode) or (named.st_dev, named.st_ino) != (held.st_dev, held.st_ino)):
        raise ValueError("scratch parent identity")
    name = "reader-mount-" + secrets.token_hex(16)
    os.mkdir(name, 0o700, dir_fd=scratch_fd)
    root_fd = os.open(name, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW | os.O_CLOEXEC, dir_fd=scratch_fd)
    try:
        relative = os.stat(name, dir_fd=scratch_fd, follow_symlinks=False)
        root = scratch / name
        visible = root.lstat()
        root_info = os.fstat(root_fd)
        named_parent = scratch.lstat()
        if ((relative.st_dev, relative.st_ino) != (root_info.st_dev, root_info.st_ino)
                or (visible.st_dev, visible.st_ino) != (root_info.st_dev, root_info.st_ino)
                or (named_parent.st_dev, named_parent.st_ino) != (held.st_dev, held.st_ino)):
            raise ValueError("generated root identity")
        validate_generated(root)
        return root, root_fd
    except OSError:
        os.close(root_fd)
        raise ValueError("generated root identity") from None
    except BaseException:
        os.close(root_fd)
        raise


def ensure_no_children():
    try:
        os.waitpid(-1, os.WNOHANG)
    except ChildProcessError:
        return
    raise ValueError("unreaped or surviving fixture child")


def child(scratch, scratch_fd, fd, source, expected_digest, parent_namespace):
    if os.getpid() != 1:
        raise ValueError("private PID namespace unavailable")
    if os.stat("/proc/self/ns/mnt").st_ino == parent_namespace:
        raise ValueError("mount namespace unchanged")
    named_scratch = scratch.lstat()
    held_scratch = os.fstat(scratch_fd)
    if not stat.S_ISDIR(named_scratch.st_mode) or (named_scratch.st_dev, named_scratch.st_ino) != (held_scratch.st_dev, held_scratch.st_ino):
        raise ValueError("scratch parent identity")
    # Creation occurs only here, after entering the private PID and mount namespaces.
    root, root_fd = create_generated(scratch, scratch_fd)
    before = validate_generated(root)
    held_root = os.fstat(root_fd)
    if (held_root.st_dev, held_root.st_ino) != (before.st_dev, before.st_ino):
        os.close(root_fd)
        raise ValueError("generated root capability")
    private = subprocess.run(["/usr/bin/mount", "--make-rprivate", "/"], capture_output=True, check=False, timeout=10)
    if private.returncode: raise ValueError("private mount propagation unavailable")
    capability_path = f"/proc/self/fd/{root_fd}"
    mounted = subprocess.run(["/usr/bin/mount", "--bind", capability_path, capability_path], pass_fds=(root_fd,), capture_output=True, check=False, timeout=10)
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
        ensure_no_children()
        print(json.dumps({"declaredSource":source, "sourceBinding":"external-build-workflow", "binarySha256":expected_digest,
                          "platform":"linux", "architecture":platform.machine(), "rootFence":"private-bind-mount", "processFence":"private-pid-namespace", "results":results}), flush=True)
    finally:
        os.close(held)
        os.close(root_fd)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--scratch", type=Path, required=True)
    parser.add_argument("--reader", type=Path, required=True)
    parser.add_argument("--source", choices=study.READERS, required=True)
    parser.add_argument("--sha256", required=True)
    args = parser.parse_args()
    if sys.platform != "linux" or not args.scratch.is_absolute() or not args.scratch.is_dir() or not args.reader.is_absolute():
        raise ValueError("isolated Linux fixture required")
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
        scratch_fd = os.open(args.scratch, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW | os.O_CLOEXEC)
        read_end, write_end = os.pipe()
        outer = None
        try:
            parent_namespace = os.stat("/proc/self/ns/mnt").st_ino
            uid, gid = os.getuid(), os.getgid()
            outer = os.fork()
            if outer == 0:
                try:
                    os.close(read_end)
                    os.setsid()
                    os.unshare(os.CLONE_NEWUSER)
                    Path("/proc/self/setgroups").write_text("deny")
                    Path("/proc/self/uid_map").write_text(f"0 {uid} 1\n")
                    Path("/proc/self/gid_map").write_text(f"0 {gid} 1\n")
                    os.unshare(os.CLONE_NEWNS | os.CLONE_NEWPID)
                    init = os.fork()
                    if init == 0:
                        try:
                            os.dup2(write_end, 1)
                            os.close(write_end)
                            child(args.scratch, scratch_fd, sealed, args.source, args.sha256, parent_namespace)
                            os._exit(0)
                        except BaseException:
                            os._exit(1)
                    os.close(write_end)
                    _, status = os.waitpid(init, 0)
                    os._exit(0 if os.waitstatus_to_exitcode(status) == 0 else 1)
                except BaseException:
                    os._exit(1)
            os.close(write_end)
            write_end = None
            deadline = time.monotonic() + 240
            output = bytearray()
            while True:
                remaining = deadline - time.monotonic()
                if remaining <= 0: raise TimeoutError("generated study timed out")
                ready, _, _ = select.select([read_end], [], [], remaining)
                if not ready: raise TimeoutError("generated study timed out")
                block = os.read(read_end, 65536)
                if not block: break
                output.extend(block)
                if len(output) > 1024 * 1024: raise ValueError("generated study output bound")
            _, status = os.waitpid(outer, 0)
            outer = None
            if os.waitstatus_to_exitcode(status) != 0: raise RuntimeError("generated study unavailable; fixture retained")
            print(output.decode("utf-8").strip())
        finally:
            if outer is not None:
                try: os.killpg(outer, signal.SIGKILL)
                except ProcessLookupError:
                    try: os.kill(outer, signal.SIGKILL)
                    except ProcessLookupError: pass
                os.waitpid(outer, 0)
            os.close(read_end)
            if write_end is not None: os.close(write_end)
            os.close(scratch_fd); os.close(sealed)
    finally:
        os.close(fd)


if __name__ == "__main__":
    main()
