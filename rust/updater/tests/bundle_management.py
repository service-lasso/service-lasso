"""Generated Linux installer-exit management, never runtime selection authority."""
import ctypes
import hashlib
import json
import os
import queue
import select
import shutil
import signal
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

if not __debug__ or sys.platform != "linux" or len(sys.argv) not in (4, 5, 6):
    raise SystemExit("Linux fixture, generated release and archive required")
fixture, release, archive = (Path(p).resolve(strict=True) for p in sys.argv[1:4])
identity = json.loads(release.read_text())
case = sys.argv[4] if len(sys.argv) >= 5 else "normal"
killed = len(sys.argv) == 6
assert not killed or sys.argv[5] == "--kill-preparer"
assert case in ("normal", "uncertain", "missing")
source_root = Path(__file__).resolve().parents[3]
def git(*args):
    return subprocess.check_output(["git", *args], cwd=source_root, text=True).strip()
head = git("rev-parse", "HEAD")
assert not git("status", "--porcelain")
fixture_sha = hashlib.sha256(fixture.read_bytes()).hexdigest()
assert hashlib.sha256(archive.read_bytes()).hexdigest() == identity["sha256"]
# This controller becomes the explicit parent of the fixture's canonical child.
assert ctypes.CDLL(None, use_errno=True).prctl(36, 1, 0, 0, 0) == 0
root = Path(tempfile.mkdtemp(prefix="sl-management-exit-", dir=Path.home()))
root.chmod(0o700)
env = {"PATH": ""}
def args(mode):
    return [fixture, release, archive, identity["sourceCommit"], identity["version"], root, mode]
def frame(stream, timeout=150):
    rows = queue.Queue()
    threading.Thread(target=lambda: rows.put(stream.readline(16385)), daemon=True).start()
    raw = rows.get(timeout=timeout)
    assert len(raw) <= 16384 and raw.endswith(b"\n"), "incomplete private fixture frame"
    return json.loads(raw)
def installation_bytes():
    rows = {}
    for base in [root / ".service-lasso", *root.glob(".bundle-runtime-*")]:
        for path in sorted(base.rglob("*")):
            meta = path.lstat()
            assert not path.is_symlink()
            if path.is_file():
                rows[str(path.relative_to(root))] = (meta.st_dev, meta.st_ino, meta.st_mode,
                    meta.st_uid, meta.st_gid, meta.st_nlink, hashlib.sha256(path.read_bytes()).hexdigest())
    return rows

def wait_owned(pid, fd, timeout=30):
    poll = select.poll()
    poll.register(fd, select.POLLIN)
    assert poll.poll(int(timeout * 1000)), "owned canonical exit deadline"
    observed, status = os.waitpid(pid, 0)
    assert observed == pid
    return status

preparer = manager = None
canonical_pid = canonical_fd = None
validated_child = False
passed = False
preparer_fd = None
try:
    mode = "prepare-management-detach-uncertain" if case == "uncertain" else "prepare-management-detach"
    preparer = subprocess.Popen(args(mode + ("-kill" if killed else "")), env=env,
        stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    if killed:
        preparer_fd = os.pidfd_open(preparer.pid)
        proc = Path(f"/proc/{preparer.pid}")
        status = (proc / "stat").read_text().rsplit(")", 1)[1].split()
        assert int(status[1]) == os.getpid(), "preparer parent changed"
        executable = (proc / "exe").resolve(strict=True)
        assert executable == fixture and hashlib.sha256(executable.read_bytes()).hexdigest() == fixture_sha
    private = frame(preparer.stdout)
    if killed:
        signal.pidfd_send_signal(preparer_fd, signal.SIGKILL)
    assert preparer.wait(timeout=10) == (-signal.SIGKILL if killed else 0), "preparing installer exit differs"
    canonical_pid = private["canonicalPid"]
    assert isinstance(canonical_pid, int) and canonical_pid > 1
    canonical_fd = os.pidfd_open(canonical_pid)
    proc = Path(f"/proc/{canonical_pid}")
    status = (proc / "stat").read_text().rsplit(")", 1)[1].split()
    assert int(status[1]) == os.getpid(), "canonical child not retained by controller"
    executable = (proc / "exe").resolve(strict=True)
    assert executable.parent.parent == root and executable.parent.name.startswith(".bundle-runtime-")
    assert executable.name == "service-lasso"
    assert hashlib.sha256(executable.read_bytes()).hexdigest() == identity["files"]["service-lasso"]["sha256"]
    validated_child = True
    # No original installer process or its preparation/installation handles remain.
    if case == "missing":
        corrupted = subprocess.run(args("remove-runtime"), env=env, capture_output=True, timeout=30)
        assert corrupted.returncode == 0
    before = installation_bytes()
    manager = subprocess.Popen(args("manage-detached"), env=env,
        stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    if case != "normal":
        output, error = manager.communicate(json.dumps(private).encode() + b"\n", timeout=150)
        del private
        assert manager.returncode != 0 and not output
        expected = b"runtime custody unavailable" if case == "uncertain" else b"bundle runtime custody missing or foreign"
        assert expected in error, "unexpected management refusal"
        assert installation_bytes() == before, "refused management changed installation bytes/identity"
        preparer.stdin.close()
        assert os.waitstatus_to_exitcode(wait_owned(canonical_pid, canonical_fd)) == 0
        validated_child = False
        assert installation_bytes() == before, "stopping refused runtime changed installation custody"
        assert git("rev-parse", "HEAD") == head and not git("status", "--porcelain")
        assert hashlib.sha256(fixture.read_bytes()).hexdigest() == fixture_sha
        assert hashlib.sha256(archive.read_bytes()).hexdigest() == identity["sha256"]
        passed = True
        print(json.dumps(dict(classification="generated-linux-installer-exit-management-refusal",
            qualificationSourceRevision=head, fixtureSha256=fixture_sha,
            archiveSha256=identity["sha256"], case=case, preparingInstallerExited=True, preparingInstallerKilled=killed,
            freshManagementRefused=True, installationUnchanged=True,
            retainedUncertainCustody=str(root), productionAdmission=False, selectionAuthorized=False)))
        raise SystemExit(0)
    manager.stdin.write(json.dumps(private).encode() + b"\n")
    manager.stdin.flush()
    del private  # ephemeral controlled credential is never included in the receipt
    assert frame(manager.stdout)["phase"] == "LiveReopened"
    preparer.stdin.close()  # only now deliver EOF to the inherited canonical pipe
    assert os.waitstatus_to_exitcode(wait_owned(canonical_pid, canonical_fd)) == 0
    validated_child = False
    manager.stdin.write(b"stopped\n")
    manager.stdin.flush()
    receipt = frame(manager.stdout)
    assert manager.wait(timeout=10) == 0
    assert receipt["retired"]["removedPayloads"] == 6
    assert receipt["retired"]["residualDirectory"] is None
    assert not list(root.glob(".bundle-runtime-*"))
    assert git("rev-parse", "HEAD") == head and not git("status", "--porcelain")
    assert hashlib.sha256(fixture.read_bytes()).hexdigest() == fixture_sha
    assert hashlib.sha256(archive.read_bytes()).hexdigest() == identity["sha256"]
    passed = True
    print(json.dumps(dict(classification="generated-linux-installer-process-exit-management",
        qualificationSourceRevision=head, fixtureSha256=fixture_sha,
        archiveSha256=identity["sha256"], preparingInstallerExited=True, preparingInstallerKilled=killed,
        freshManagementProcess=True, liveRetirementRefused=True,
        canonicalExitConfirmed=True, removedPayloads=6,
        productionAdmission=False, selectionAuthorized=False)))
finally:
    if preparer and preparer.stdin and not preparer.stdin.closed:
        preparer.stdin.close()
    if validated_child:
        poll = select.poll()
        poll.register(canonical_fd, select.POLLIN)
        if not poll.poll(10000):
            signal.pidfd_send_signal(canonical_fd, signal.SIGKILL)
        os.waitpid(canonical_pid, 0)
    for child in (manager, preparer):
        if child:
            if child.poll() is None:
                child.kill()
                child.wait(timeout=10)
            for stream in (child.stdin, child.stdout, child.stderr):
                if stream and not stream.closed:
                    stream.close()
    if canonical_fd is not None:
        os.close(canonical_fd)
    if preparer_fd is not None:
        os.close(preparer_fd)
    if passed and case == "normal":
        shutil.rmtree(root)
    else:
        print("Retained generated management fixture", root, file=sys.stderr)
