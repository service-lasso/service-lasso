"""Exercise the real gateway against deliberately incorrect private protocol replies."""
import json
from pathlib import Path
import secrets
import select
import shutil
import subprocess
import sys
import tempfile
from urllib.error import HTTPError
from urllib.request import Request, urlopen


def require(condition, message):
    if not condition:
        raise AssertionError(message)


def main(disconnect):
    bins = Path(sys.argv[1]).resolve()
    root = Path(tempfile.mkdtemp(prefix="native-isolation-"))
    work = root / "workspace"
    svc = root / "services" / "demo"
    work.mkdir(mode=0o700)
    svc.mkdir(parents=True)
    (svc / "service.json").write_text(json.dumps({
        "id": "demo", "name": "Demo", "executable": str(bins / "lasso-process-fixture"),
        "args": ["sleep"]
    }))
    token = secrets.token_hex(32)
    owner = subprocess.Popen(
        [bins / "lasso-gateway", work, svc.parent, bins / "lasso-process-custodian",
         bins / "examples" / "faults"],
        stdin=subprocess.PIPE, stdout=subprocess.PIPE,
        env=dict(PATH="", SERVICE_LASSO_API_TOKEN=token, LASSO_OBSERVER_TOKEN=secrets.token_hex(32)))

    def event():
        require(select.select([owner.stdout], [], [], 10)[0], "gateway event timeout")
        return json.loads(owner.stdout.readline())

    def request(path, action=False):
        req = Request(api + path, data=b'{"confirm":true}' if action else None,
                      headers={"Authorization": "Bearer " + token, "Content-Type": "application/json"})
        with urlopen(req, timeout=8) as response:
            return json.load(response)

    success = False
    try:
        current = event()
        api = current["api"]
        service = request("/api/services/demo/start", True)["state"]["pid"]
        if disconnect:
            require(request("/api/health?fault=disconnect")["status"] == "ok", "read failed")
            require(event()["epoch"] == 2, "read recovery failed")
            try:
                request("/api/services/demo/restart", True)
                raise AssertionError("write was replayed")
            except HTTPError as error:
                require(error.code == 503, "wrong mutation rejection")
            require(event()["epoch"] == 3, "mutation recovery failed")
            require(request("/api/services")["services"][0]["lifecycle"]["pid"] == service,
                    "mutation changed service")
            print("PASS one GET reissue, no automatic POST replay")
        for fault in [] if disconnect else ["epoch", "revision", "identity", "effect", "timeout"]:
            try:
                request("/api/health?fault=" + fault)
                raise AssertionError("accepted invalid reply")
            except HTTPError as error:
                require(error.code == 503, "incorrect isolation status")
            next_worker = event()
            require(next_worker["event"] == "recovered" and
                    next_worker["epoch"] == current["epoch"] + 1 and
                    next_worker["pid"] != current["pid"], "incorrect replacement")
            current = next_worker
            row = request("/api/services")["services"][0]["lifecycle"]
            require(row["running"] and row["pid"] == service, "custody changed")
            print("PASS", fault, "worker replaced, managed PID retained")
        require(not request("/api/services/demo/stop", True)["state"]["running"], "stop failed")
        success = True
    finally:
        owner.stdin.close()
        try:
            code = owner.wait(timeout=15)
        except subprocess.TimeoutExpired:
            owner.kill()
            owner.wait(timeout=5)
            raise
        if success and code == 0:
            shutil.rmtree(root)
        else:
            print("Retained unconfirmed fixture", root, file=sys.stderr)
            require(code == 0, "shutdown failed")


if __name__ == "__main__":
    main(False)
    main(True)
