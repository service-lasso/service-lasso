"""Linux developer qualification. Downloads only the catalog-pinned Echo release."""
import hashlib
import json
import os
from pathlib import Path
import secrets
import select
import shutil
import signal
import socket
import subprocess
import sys
import tempfile
from urllib.error import HTTPError
from urllib.request import Request, urlopen


def event(owner):
    assert select.select([owner.stdout], [], [], 15)[0], "gateway deadline"
    return json.loads(owner.stdout.readline())


def action(base, name, expected=200):
    req = Request(base + "/api/services/echo-service/" + name,
                  data=b'{"confirm":true}', headers={
                      "Authorization": "Bearer " + admin,
                      "Content-Type": "application/json",
                      "Idempotency-Key": secrets.token_hex(20)})
    try:
        with urlopen(req, timeout=90) as response:
            assert expected == response.status
            return json.load(response)["state"]
    except HTTPError as error:
        if expected != error.code:
            raise


def healthy(port):
    with urlopen(f"http://127.0.0.1:{port}/health", timeout=4) as response:
        assert response.status == 200


def session(warm):
    owner = subprocess.Popen(
        [bin_dir / "lasso-gateway", workspace, catalog,
         bin_dir / "lasso-process-custodian", bin_dir / "lasso-api"],
        cwd=root, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
        env={"PATH": str(bin_dir), "SERVICE_LASSO_API_TOKEN": admin,
             "LASSO_TRIAL_ECHO_OBSERVATION": "1", "LASSO_OBSERVER_TOKEN": secrets.token_hex(32)}
    )
    try:
        ready = event(owner)
        base = ready["api"]
        if not warm:
            action(base, "start", 409)
            action(base, "config", 409)
        installed = action(base, "install")
        assert installed["reused"] is warm
        configured = action(base, "config")
        assert configured["configured"] and not configured["running"]
        state = action(base, "start")
        assert state["healthy"]
        port = manifest["ports"]["health"]
        healthy(port)
        pid = ready["pid"]
        with os.fdopen(os.pidfd_open(pid), "rb", buffering=0) as worker:
            children = [int(child) for path in Path(f"/proc/{owner.pid}/task").glob("*/children")
                        for child in path.read_text().split()]
            assert pid in children
            signal.pidfd_send_signal(worker.fileno(), signal.SIGKILL)
        recovered = event(owner)
        assert recovered["event"] == "recovered" and recovered["pid"] != pid
        healthy(port)
        req = Request(base + "/api/services", headers={"Authorization": "Bearer " + admin})
        with urlopen(req, timeout=5) as response:
            assert json.load(response)["services"][0]["lifecycle"]["pid"] == state["pid"]
        restarted = action(base, "restart")
        assert restarted["healthy"] and restarted["pid"] != state["pid"]
        healthy(port)
        assert not action(base, "stop")["running"]
        return {"reused": warm, "sha256": installed["sha256"], "service": state["pid"],
                "worker": pid, "recovered": recovered["pid"], "restart": restarted["pid"]}
    finally:
        owner.stdin.close()
        try:
            status = owner.wait(timeout=25)
        except subprocess.TimeoutExpired:
            owner.kill()
            owner.wait(timeout=10)
            raise
        finally:
            owner.stdout.close()
        if status:
            raise RuntimeError(f"gateway exited with status {status}")


if __name__ == "__main__":
    if not __debug__ or sys.platform != "linux":
        raise SystemExit("Use Linux Python with assertions enabled")
    source = Path(sys.argv[1]).resolve()
    manifest = json.loads((Path(__file__).resolve().parents[3] /
                           "services/echo-service/service.json").read_text())
    admin = secrets.token_hex(32)
    root = Path(tempfile.mkdtemp(prefix="native-echo-"))
    try:
        bin_dir, workspace, catalog = root / "bin", root / "workspace", root / "catalog"
        for folder in [bin_dir, workspace, catalog / "echo-service"]:
            folder.mkdir(mode=0o700, parents=True)
        hashes = {}
        for name in ["lasso-api", "lasso-gateway", "lasso-process-custodian"]:
            target = Path(shutil.copy2(source / name, bin_dir))
            hashes[name] = hashlib.sha256(target.read_bytes()).hexdigest()
        ports = [socket.socket() for _ in manifest["ports"]]
        for name, sock in zip(manifest["ports"], ports):
            sock.bind(("127.0.0.1", 0))
            manifest["ports"][name] = sock.getsockname()[1]
        (catalog / "echo-service/service.json").write_text(json.dumps(manifest))
        for sock in ports:
            sock.close()
        cold, warm = session(False), session(True)
        assert cold["sha256"] == warm["sha256"]
        print(json.dumps({"binaries": hashes, "cold": cold, "warm": warm}))
    except BaseException:
        print("Retained failed installation", root, file=sys.stderr)
        raise
    else:
        shutil.rmtree(root)
