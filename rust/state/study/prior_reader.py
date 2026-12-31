"""Generated-only phase shapes; never open or select a pre-existing workspace."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import stat
import subprocess
import sys
import tempfile

READERS = (
    "697d6a4f30e8e8ffcf8ae0cae28eba42a54bcf0c",
    "0b8449f58bdf9dee7f0f33dd418b26f32de15083",
    "556058342d112866a3d0154f00b8bfd3f6a742e5",
)
PHASES = ("ordinary", "candidate", "journal", "published", "accepted", "committed")


def security(path):
    if os.name != "nt":
        return None
    # Compare security descriptors without emitting paths, principals or raw ACLs.
    result = subprocess.run(["icacls", str(path)], capture_output=True, check=True, timeout=15)
    return hashlib.sha256(result.stdout).hexdigest()


def snapshot(root):
    rows = {}
    for base, dirs, files in os.walk(root, followlinks=False):
        dirs.sort()
        files.sort()
        for name in sorted(dirs + files):
            path = Path(base) / name
            rel = path.relative_to(root).as_posix()
            info = path.lstat()
            if stat.S_ISLNK(info.st_mode) or not (stat.S_ISDIR(info.st_mode) or stat.S_ISREG(info.st_mode)):
                raise ValueError("unexpected fixture member")
            digest = hashlib.sha256(path.read_bytes()).hexdigest() if stat.S_ISREG(info.st_mode) else None
            rows[rel] = ("file" if digest is not None else "directory", info.st_dev, info.st_ino,
                         stat.S_IMODE(info.st_mode), info.st_uid, info.st_gid,
                         getattr(info, "st_file_attributes", None), security(path), digest)
    info = root.lstat()
    rows["."] = ("directory", info.st_dev, info.st_ino, stat.S_IMODE(info.st_mode), info.st_uid,
                  info.st_gid, getattr(info, "st_file_attributes", None), security(root), None)
    return rows


def invoke(binary, root, action):
    return subprocess.run([str(binary), str(root), action], stdout=subprocess.PIPE,
                          stderr=subprocess.PIPE, timeout=30, check=False)


def put(path, payload):
    fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
    with os.fdopen(fd, "wb") as stream:
        stream.write(json.dumps(payload, separators=(",", ":")).encode())


def shape(root, phase):
    state = root / ".service-lasso" / "native-state"
    current = json.loads((state / "state.json").read_bytes())
    after = dict(current, generation=current["generation"] + 1, minimumReaderVersion=3)
    if phase == "ordinary":
        return
    if phase in ("candidate", "journal"):
        put(state / "candidate.json", after)
    if phase in ("journal", "published", "accepted"):
        put(state / "journal.json", {"schema": "service-lasso.native-journal.v1", "before": current, "after": after})
    if phase in ("published", "accepted", "committed"):
        (state / "state.json").write_bytes(json.dumps(after, separators=(",", ":")).encode())
    if phase in ("accepted", "committed"):
        (state / "accepted.json").write_bytes(json.dumps(after, separators=(",", ":")).encode())


def run(reader, scratch):
    owned = Path(tempfile.mkdtemp(prefix="reader-floor-study-", dir=scratch))
    try:
        results = []
        for phase in PHASES:
            root = owned / phase
            if invoke(reader, root, "create").returncode:
                raise RuntimeError("fixture creation failed")
            shape(root, phase)
            before = snapshot(root)
            result = invoke(reader, root, "inspect")
            after = snapshot(root)
            if phase == "ordinary":
                if result.returncode != 0 or before != after:
                    raise RuntimeError("ordinary control failed")
            elif phase == "candidate":
                candidate = ".service-lasso/native-state/candidate.json"
                expected = dict(before)
                del expected[candidate]
                if result.returncode != 0 or after != expected:
                    raise RuntimeError("candidate control changed unexpected state")
            elif result.returncode == 0 or after != before:
                raise RuntimeError("published floor failed closed comparison")
            results.append({"phase": phase, "outcome": "opened" if result.returncode == 0 else "refused", "snapshot": "matched"})
        shutil.rmtree(owned)
        return results
    except BaseException:
        # Keep the entire exclusively created fixture for investigation.
        raise


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--scratch", required=True, type=Path)
    parser.add_argument("--reader", required=True, type=Path)
    parser.add_argument("--source", required=True, choices=READERS)
    parser.add_argument("--sha256", required=True)
    args = parser.parse_args()
    if not args.scratch.is_absolute() or not args.scratch.is_dir() or not args.reader.is_absolute() or not args.reader.is_file():
        raise ValueError("absolute existing scratch and reader required")
    digest = hashlib.sha256(args.reader.read_bytes()).hexdigest()
    if digest != args.sha256 or len(digest) != 64:
        raise ValueError("reader digest mismatch")
    results = run(args.reader, args.scratch)
    print(json.dumps({"source": args.source, "binarySha256": digest, "platform": sys.platform, "results": results}))


if __name__ == "__main__":
    main()
