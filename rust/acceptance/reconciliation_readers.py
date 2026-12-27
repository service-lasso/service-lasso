"""Actual previous-v2 process refusal; State fence only, no reconciliation effects."""
import hashlib
import json
from pathlib import Path
import selectors
import shutil
import subprocess
import sys
import tempfile


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def image(root):
    result = {}
    for path in [root, *sorted(root.rglob("*"))]:
        stat = path.lstat()
        if path.is_symlink():
            raise ValueError("redirected proof path")
        result[str(path.relative_to(root))] = [stat.st_ino, stat.st_mode, stat.st_nlink,
            stat.st_size, stat.st_mtime_ns, stat.st_ctime_ns,
            digest(path) if path.is_file() else None]
    return result


def execute(new, old, old_sha):
    if digest(old) != old_sha:
        raise ValueError("previous reader identity changed")
    new_sha = digest(new)
    refused = 0
    rows = []
    tmp = tempfile.mkdtemp(prefix="sl2515-reader-")
    try:
        for phase in ["CandidateSynced", "JournalSynced", "Published", "Accepted", "Cleaned", "complete"]:
            root = Path(tmp) / phase
            if phase == "complete":
                subprocess.run([new, root, "create", "none"], check=True, timeout=10, capture_output=True)
            else:
                child = subprocess.Popen([new, root, "create", phase], stdout=subprocess.PIPE, stderr=subprocess.PIPE)
                try:
                    with selectors.DefaultSelector() as watch:
                        watch.register(child.stdout, selectors.EVENT_READ)
                        if not watch.select(10) or child.stdout.readline() != b"READY\n":
                            raise ValueError("missing real persistence seam")
                finally:
                    child.kill()
                    child.wait(timeout=5)
                if child.returncode == 0:
                    raise ValueError("controlled owner did not die")
            if phase == "CandidateSynced":
                state = root / ".service-lasso/native-state"
                before = (state / "state.json").read_bytes()
                subprocess.run([old, root, "inspect"], check=True, timeout=10, capture_output=True)
                if (state / "candidate.json").exists() or (state / "state.json").read_bytes() != before:
                    raise ValueError("pre-journal candidate became authoritative")
                rows.append({"phase": phase, "priorReader": "discarded uncommitted candidate; original v2 head unchanged"})
                continue
            for mode in ["inspect", "commit", "hold"]:
                before = image(root)
                result = subprocess.run([old, root, mode], timeout=10, capture_output=True)
                if result.returncode == 0 or b"unsupported" not in result.stderr.lower() or image(root) != before:
                    raise ValueError("prior reader did not refuse before writes/readiness")
                refused += 1
            result = subprocess.run([new, root, "later", "none"], check=True, timeout=10, capture_output=True)
            expected = b"2\n" if phase == "JournalSynced" else b"3\n"
            if result.stdout != expected:
                raise ValueError("new reader changed commit point or unrelated commit fence")
            rows.append({"phase": phase, "priorReaderRefusals": 3, "laterMinimum": int(expected)})
        if digest(new) != new_sha or digest(old) != old_sha:
            raise ValueError("reader identity changed during proof")
        result = {"previousReaderSha256": old_sha, "candidateSha256": new_sha,
            "priorReaderRefusals": refused, "phases": rows, "stateFenceOnly": True,
            "runtimeReconciliation": False, "activation": False, "qualified": False}
    except BaseException:
        print(f"retained failed reader fixture: {tmp}", file=sys.stderr)
        raise
    else:
        shutil.rmtree(tmp)
        return result


if __name__ == "__main__":
    if len(sys.argv) != 4:
        raise SystemExit("expected candidate fixture, previous state-fixture, previous sha256")
    print(json.dumps(execute(Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve(), sys.argv[3])))
