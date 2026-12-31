"""Generated-only phase shapes; never open or select a pre-existing workspace."""
import argparse
import hashlib
import json
import os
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
PHASES = ("ordinary", "candidate", "journal", "published", "accepted", "committed")


def snapshot(root):
    # Until cross-platform held-handle snapshot custody is independently proved,
    # no native prior-reader execution is admitted by this draft controller.
    raise RuntimeError("held snapshot custody unavailable")


def invoke(binary, root, action):
    return subprocess.run([str(binary), str(root), action], stdout=subprocess.PIPE,
                          stderr=subprocess.PIPE, timeout=30, check=False)


def put(path, payload):
    fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
    with os.fdopen(fd, "wb") as stream:
        stream.write(json.dumps(payload, separators=(",", ":")).encode())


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
            seed(root)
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
    # Refuse before spawning a reader until held namespace custody is available.
    snapshot(args.scratch)
    digest = hashlib.sha256(args.reader.read_bytes()).hexdigest()
    if digest != args.sha256 or len(digest) != 64:
        raise ValueError("reader digest mismatch")
    results = run(args.reader, args.scratch)
    print(json.dumps({"source": args.source, "binarySha256": digest, "platform": sys.platform, "results": results}))


if __name__ == "__main__":
    main()
