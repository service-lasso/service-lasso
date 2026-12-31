"""Generated-only phase shapes; never open or select a pre-existing workspace."""
import argparse
import hashlib
import json
import os
import platform
from pathlib import Path
import stat
import subprocess
import sys
import tempfile

READERS = (
    "697d6a4f30e8e8ffcf8ae0cae28eba42a54bcf0c",
    "0b8449f58bdf9dee7f0f33dd418b26f32de15083",
    "556058342d112866a3d0154f00b8bfd3f6a742e5",
)
PHASES = ("ordinary", "candidate", "staged-journal", "partial-journal", "journal", "restaged", "published", "accepted", "committed")


def snapshot_held_posix(root):
    """Snapshot one generated tree with no-follow handle-relative traversal."""
    if os.name != "posix":
        raise RuntimeError("held snapshot unavailable")
    flags = os.O_RDONLY | os.O_NOFOLLOW | os.O_CLOEXEC
    directory_flags = flags | os.O_DIRECTORY
    root_before = root.lstat()
    root_fd = os.open(root, directory_flags)
    held = [root_fd]
    result = {}
    def metadata(info):
        return (info.st_dev, info.st_ino, stat.S_IMODE(info.st_mode), info.st_uid, info.st_gid, info.st_nlink)
    def security(fd):
        digest = hashlib.sha256()
        names = sorted(os.listxattr(fd))
        for name in names:
            value = os.getxattr(fd, name)
            encoded = os.fsencode(name)
            digest.update(len(encoded).to_bytes(4, "big")); digest.update(encoded)
            digest.update(len(value).to_bytes(8, "big")); digest.update(value)
        return digest.hexdigest()
    def visit(fd, rel):
        info = os.fstat(fd)
        if not stat.S_ISDIR(info.st_mode):
            raise ValueError("fixture directory type")
        security_before = security(fd)
        result[rel] = ("directory", metadata(info), security_before, None)
        names = sorted(os.listdir(fd))
        if len(result) + len(names) > 10000:
            raise ValueError("fixture namespace bound")
        for name in names:
            before = os.stat(name, dir_fd=fd, follow_symlinks=False)
            if stat.S_ISLNK(before.st_mode):
                raise ValueError("fixture link")
            child_rel = name if rel == "." else rel + "/" + name
            if stat.S_ISDIR(before.st_mode):
                child = os.open(name, directory_flags, dir_fd=fd)
                held.append(child)
                if metadata(os.fstat(child)) != metadata(before):
                    raise ValueError("fixture directory changed")
                visit(child, child_rel)
                if metadata(os.stat(name, dir_fd=fd, follow_symlinks=False)) != metadata(before):
                    raise ValueError("fixture directory changed")
            elif stat.S_ISREG(before.st_mode) and before.st_nlink == 1 and before.st_size <= 16 * 1024 * 1024:
                child = os.open(name, flags | os.O_NONBLOCK, dir_fd=fd)
                held.append(child)
                opened = os.fstat(child)
                security_before = security(child)
                if metadata(opened) != metadata(before) or opened.st_size != before.st_size:
                    raise ValueError("fixture file changed")
                content = bytearray()
                while len(content) <= 16 * 1024 * 1024:
                    chunk = os.read(child, min(65536, 16 * 1024 * 1024 + 1 - len(content)))
                    if not chunk: break
                    content.extend(chunk)
                after = os.fstat(child)
                named = os.stat(name, dir_fd=fd, follow_symlinks=False)
                security_after = security(child)
                final = os.fstat(child)
                expected = (metadata(before), before.st_size, before.st_mtime_ns, before.st_ctime_ns)
                if (len(content) != before.st_size or security_before != security_after
                        or any((metadata(item), item.st_size, item.st_mtime_ns, item.st_ctime_ns) != expected
                               for item in (after, named, final))):
                    raise ValueError("fixture file changed")
                result[child_rel] = ("file", metadata(final), security_after, hashlib.sha256(content).hexdigest())
            else:
                raise ValueError("fixture member type")
        final = os.fstat(fd)
        if (sorted(os.listdir(fd)) != names or security(fd) != security_before
                or (metadata(final), final.st_mtime_ns, final.st_ctime_ns)
                != (metadata(info), info.st_mtime_ns, info.st_ctime_ns)):
            raise ValueError("fixture namespace changed")
    try:
        if metadata(os.fstat(root_fd)) != metadata(root_before):
            raise ValueError("fixture root changed")
        visit(root_fd, ".")
        if metadata(root.lstat()) != metadata(root_before):
            raise ValueError("fixture root changed")
        return result
    finally:
        for fd in reversed(held):
            os.close(fd)


def snapshot(root):
    # Until cross-platform held-handle snapshot custody is independently proved,
    # no native prior-reader execution is admitted by this draft controller.
    raise RuntimeError("held snapshot custody unavailable")


def invoke(binary, root, action):
    return subprocess.run([str(binary), str(root), action], stdout=subprocess.PIPE,
                          stderr=subprocess.PIPE, timeout=30, check=False)


def put_bytes(path, data):
    fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
    with os.fdopen(fd, "wb") as stream:
        stream.write(data)


def put(path, payload):
    put_bytes(path, json.dumps(payload, separators=(",", ":")).encode())


def seed(root):
    # create_private_workspace creates the namespace but does not commit a head.
    # These are generated fixtures only, not a production state transition.
    state = root / ".service-lasso" / "native-state"
    value = {"schemaVersion": "service-lasso.native-state.v1", "generation": 0, "documents": {}}
    put(state / "state.json", value)
    put(state / "accepted.json", value)


def shape(root, phase):
    state = root / ".service-lasso" / "native-state"
    current = json.loads((state / "state.json").read_bytes())
    after = dict(current, generation=current["generation"] + 1, minimumReaderVersion=3)
    if phase == "ordinary":
        return
    journal = {"schema": "service-lasso.native-journal.v1", "before": current, "after": after}
    if phase in ("candidate", "restaged"):
        put(state / "candidate.json", after)
    if phase in ("staged-journal", "partial-journal"):
        encoded = json.dumps(journal, separators=(",", ":")).encode()
        put_bytes(state / "candidate.json", encoded if phase == "staged-journal" else encoded[:len(encoded)//2])
    if phase in ("journal", "restaged", "published", "accepted"):
        put(state / "journal.json", journal)
    if phase in ("published", "accepted", "committed"):
        (state / "state.json").write_bytes(json.dumps(after, separators=(",", ":")).encode())
    if phase in ("accepted", "committed"):
        (state / "accepted.json").write_bytes(json.dumps(after, separators=(",", ":")).encode())


def run(reader, scratch, *, snapshotter=None, invoker=None):
    snapshotter = snapshot if snapshotter is None else snapshotter
    invoker = invoke if invoker is None else invoker
    owned = Path(tempfile.mkdtemp(prefix="reader-floor-study-", dir=scratch))
    try:
        results = []
        for phase in PHASES:
            root = owned / phase
            if invoker(reader, root, "create").returncode:
                raise RuntimeError("fixture creation failed")
            seed(root)
            shape(root, phase)
            before = snapshotter(root)
            result = invoker(reader, root, "inspect")
            after = snapshotter(root)
            if phase == "ordinary":
                if result.returncode != 0 or before != after:
                    raise RuntimeError("ordinary control failed")
            elif phase in ("candidate", "staged-journal", "partial-journal"):
                candidate = ".service-lasso/native-state/candidate.json"
                expected = dict(before)
                del expected[candidate]
                if result.returncode != 0 or after != expected:
                    raise RuntimeError("candidate control changed unexpected state")
            elif result.returncode == 0 or after != before:
                raise RuntimeError("published floor failed closed comparison")
            results.append({"phase": phase, "outcome": "opened" if result.returncode == 0 else "refused", "snapshot": "matched"})
        return results
    except BaseException:
        # Keep the entire exclusively created fixture for investigation.
        raise


def admit_binary(data, system, machine):
    arch = {"x86_64": "x64", "amd64": "x64", "aarch64": "arm64", "arm64": "arm64"}.get(machine.lower())
    if arch is None or len(data) < 64:
        raise ValueError("unsupported reader image")
    if system == "linux":
        expected = {"x64": 62, "arm64": 183}[arch]
        if data[:6] != b"\x7fELF\x02\x01" or int.from_bytes(data[18:20], "little") != expected or int.from_bytes(data[16:18], "little") not in (2, 3):
            raise ValueError("reader image host mismatch")
    elif system == "win32":
        offset = int.from_bytes(data[60:64], "little")
        expected = {"x64": 0x8664, "arm64": 0xaa64}[arch]
        if (data[:2] != b"MZ" or offset < 64 or offset + 26 > len(data)
                or data[offset:offset+4] != b"PE\0\0"
                or int.from_bytes(data[offset+4:offset+6], "little") != expected
                or int.from_bytes(data[offset+22:offset+24], "little") & 0x2002 != 2
                or data[offset+24:offset+26] != b"\x0b\x02"):
            raise ValueError("reader image host mismatch")
    else:
        raise ValueError("unsupported host")
    return arch


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--scratch", required=True, type=Path)
    parser.add_argument("--reader", required=True, type=Path)
    parser.add_argument("--source", required=True, choices=READERS)
    parser.add_argument("--sha256", required=True)
    args = parser.parse_args()
    if not args.scratch.is_absolute() or not args.scratch.is_dir() or not args.reader.is_absolute() or not args.reader.is_file():
        raise ValueError("absolute existing scratch and reader required")
    # Refuse before spawning a reader until held namespace custody is available.
    snapshot(args.scratch)
    image = args.reader.read_bytes()
    arch = admit_binary(image, sys.platform, platform.machine())
    digest = hashlib.sha256(image).hexdigest()
    if digest != args.sha256 or len(digest) != 64:
        raise ValueError("reader digest mismatch")
    results = run(args.reader, args.scratch)
    print(json.dumps({"declaredSource": args.source, "sourceBinding": "external-build-workflow", "binarySha256": digest, "platform": sys.platform, "architecture": arch, "results": results}))


if __name__ == "__main__":
    main()
