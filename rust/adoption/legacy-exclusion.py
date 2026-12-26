"""Linux-only transition proof. Generated workspace, retained launcher and real legacy CLI."""
import hashlib
import json
import os
from pathlib import Path
import queue
import select
import shutil
import subprocess
import sys
import tarfile
import tempfile
import threading
import time

if not __debug__ or not sys.platform.startswith("linux"):
    raise SystemExit("Linux proof with assertions required")

package, revision, digest, node = sys.argv[1:]
package = Path(package).resolve()
candidate = json.loads((package / "candidate.json").read_bytes())
assert candidate["sourceRevision"] == revision
archive = package / candidate["archive"]
assert archive.parent == package and not archive.is_symlink()
assert hashlib.sha256(archive.read_bytes()).hexdigest() == candidate["sha256"] == digest
home = Path(tempfile.mkdtemp(prefix="native-exclusive-", dir=Path.home())).resolve()
installed = home / "installed"
installed.mkdir(mode=0o700)
with tarfile.open(archive) as tar:
    assert all(m.isfile() and Path(m.name).name == m.name for m in tar)
    tar.extractall(installed, filter="data")
catalog, work, stage = home / "catalog", home / "workspace", home / "stage"
catalog.mkdir()
stage.mkdir(mode=0o700)
env = dict(HOME=str(home), TMPDIR=str(stage), PATH="",
           SERVICE_LASSO_API_TOKEN=os.urandom(32).hex(), LASSO_OBSERVER_TOKEN=os.urandom(32).hex())
legacy = dict(HOME=str(home), TMPDIR=str(stage), PATH="", XDG_STATE_HOME=str(home),
              SERVICE_LASSO_INSTANCE_REGISTRY_PATH=str(home / "instances.json"),
              SERVICE_LASSO_HOST_PORT_REGISTRY_PATH=str(home / "ports.json"))
cli = Path("dist/cli.js").resolve(strict=True)
lock = work / ".service-lasso/workspace-command.lock"


def snapshot():
    return {str(p.relative_to(work)): (p.stat().st_ino, hashlib.sha256(p.read_bytes()).hexdigest()
                                      if p.is_file() else None) for p in work.rglob("*")}


def check(label):
    before = snapshot()
    for verb in ("start", "stop", "restart"):
        cmd = [node, cli, verb, "--workspace-root", work, "--services-root", catalog, "--json"]
        result = subprocess.run(cmd, env=legacy, cwd=home, capture_output=True, timeout=12)
        assert result.returncode != 0 and b"Native workspace requires the Rust runtime" in (
            result.stdout + result.stderr), (label, verb, result.returncode)
        assert before == snapshot(), (label, verb, "workspace changed")
    print(label, "3 refusals, unchanged workspace")


def trial(loss):
    cmd = [installed / "service-lasso", "serve", "--noautostart",
           "--workspace-root", work, "--services-root", catalog]
    proc = subprocess.Popen(cmd, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                            stderr=subprocess.PIPE, cwd=home, env=env)
    events = queue.Queue()
    threading.Thread(target=lambda: events.put(proc.stdout.readline(8192)), daemon=True).start()
    handle = None
    try:
        assert json.loads(events.get(timeout=20))["event"] == "ready"
        pid = json.loads(lock.read_bytes())["pid"]
        assert pid in map(int, Path(f"/proc/{proc.pid}/task/{proc.pid}/children").read_text().split())
        handle = os.pidfd_open(pid)
        check("live")
        if loss:
            proc.kill()
            assert proc.wait(timeout=5) == -9
            check("wrapper loss")
        assert lock.exists() and not select.select([handle], [], [], 0)[0]
    finally:
        proc.stdin.close()
        proc.wait(timeout=25)
        if handle is not None:
            assert select.select([handle], [], [], 25)[0]
            os.close(handle)
    assert not lock.exists()
    if not loss:
        assert proc.returncode == 0
    check("stopped after loss" if loss else "stopped")


print("fixture", home)
trial(False)
trial(True)
shutil.rmtree(home)
print(json.dumps(dict(ok=True, native=revision, checks=15, historicalReadersUpdated=False)))
