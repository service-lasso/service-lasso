"""Linux development proof with explicit installed TUI and owned, disposable services."""
import argparse
from contextlib import contextmanager
import shutil
import sys
import json
import os
from pathlib import Path
import re
import secrets
import shlex
import signal
import subprocess as sp
import tempfile
import time
from urllib.error import HTTPError
from urllib.request import Request, urlopen


def require(condition, message):
    if not condition:
        raise AssertionError(message)


@contextmanager
def evidence_root():
    root = tempfile.mkdtemp(prefix="lasso-operator-proof-")
    try:
        yield root
    except BaseException:
        print("Retained failed operator workspace", root, file=sys.stderr)
        raise
    else:
        shutil.rmtree(root)


def check_cli(command, response):
    require(isinstance(response, dict) and "error" not in response and response.get("ok") is not False,
            "CLI error envelope")
    if command == ["instance", "status"]:
        require(response["service"] == "service-lasso" and response["status"] == "ok"
                and response["api"]["status"] == "up", "instance unavailable")
    elif command == ["operator", "discovery"]:
        require(re.fullmatch("[a-f0-9]{64}", response["metadataRevision"])
                and "detail" in response["supportedJourneys"], "discovery missing")
    elif command == ["operator", "availability", "demo"]:
        require(response["serviceId"] == "demo" and response["availability"]["available"] is True
                and response["mutationBindings"] and response["capabilities"],
                "authorized lifecycle availability missing")
    else:
        if command == ["operator", "detail", "demo"]:
            row = response["summary"]
        else:
            require(len(response["rows"]) == 1, "unexpected service count")
            row = response["rows"][0]
        require(row["serviceId"] == "demo" and row["displayName"] == "Native Demo"
                and row["running"] == "yes", "demo not running")


def live_uptime(frame, api, previous=None):
    """Use the live Stack inspector's measured uptime, never the header clock."""
    if not (re.search(r"RUST · CORE", frame)
            and re.search(re.escape(api) + r" +▾ +Current +● +1 healthy\b", frame)
            and re.search(r"Services · 1\b", frame)
            and re.search(r"› +demo +● +healthy\b", frame)
            and "Native Demo" in frame):
        return None
    match = re.search(r"│ +Uptime +(\d+)s +│", frame)
    if match:
        seconds = int(match[1])
        if seconds > 0 and (previous is None or seconds > previous):
            return seconds
    return None


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bin", type=Path, required=True)
    parser.add_argument("--tui", type=Path, required=True)
    parser.add_argument("--cli", type=Path)
    args = parser.parse_args()
    bins = args.bin.resolve()
    tui = args.tui.resolve(strict=True)
    admin, observer = secrets.token_hex(32), secrets.token_hex(32)
    socket = "lasso-" + secrets.token_hex(10)

    def safe(data):
        require(admin not in data and observer not in data, "credential exposure")
        return data

    def tm(*command):
        task = sp.run(["tmux", "-f", "/dev/null", "-L", socket, *command], capture_output=True,
                      text=True, timeout=6, env=dict(PATH=os.defpath, HOME=tmp, TERM="xterm-256color",
                                               SERVICE_LASSO_API_TOKEN=admin))
        if command[0] == "new-session":
            require(task.returncode == 0, "terminal launch failed")
        if command[0] == "kill-server":
            # A terminal which exited itself already has no session.
            probe = sp.run(["tmux", "-L", socket, "has-session", "-t", "proof"],
                           capture_output=True, timeout=6)
            require(probe.returncode == 1 and (not task.returncode or
                    "no server running" in task.stderr or "No such file" in task.stderr),
                    "terminal teardown unconfirmed")
        return safe(task.stdout)

    with evidence_root() as tmp:
        workspace = Path(tmp) / "workspace"
        workspace.mkdir(mode=0o700)
        service = Path(tmp) / "services" / "demo"
        service.mkdir(parents=True)
        (service / "service.json").write_text(json.dumps({
            "id": "demo", "name": "Native Demo",
            "executable": str(bins / "lasso-process-fixture"), "args": ["sleep"]
        }))
        cmd = [bins / "lasso-gateway", workspace, service.parent,
               bins / "lasso-process-custodian", bins / "lasso-api"]
        proc = sp.Popen(cmd, env=dict(PATH="", SERVICE_LASSO_API_TOKEN=admin,
                                      LASSO_OBSERVER_TOKEN=observer),
                        stdin=sp.PIPE, stdout=sp.PIPE, text=True)

        def event():
            import select
            require(select.select([proc.stdout], [], [], 12)[0], "event timeout")
            return json.loads(safe(proc.stdout.readline()))

        def request(path, role=admin, data=None, status=200, key=None):
            headers = {"content-type": "application/json"}
            if role:
                headers["x-service-lasso-admin-token"] = role
            if key:
                headers["Idempotency-Key"] = key
            body = None if data is None else json.dumps(data).encode()
            try:
                response = urlopen(Request(api + path, data=body, headers=headers), timeout=6)
            except HTTPError as error:
                response = error
            with response:
                require(response.status == status, f"{path} returned {response.status}")
                return json.loads(safe(response.read().decode()))

        def current(previous=None):
            deadline = time.monotonic() + 15
            while time.monotonic() < deadline:
                frame = tm("capture-pane", "-p", "-t", "proof")
                seconds = live_uptime(frame, api, previous)
                if seconds is not None:
                    return seconds
                time.sleep(0.2)
            raise AssertionError("TUI never refreshed with the live service")

        def pane_pid():
            return int(tm("display-message", "-p", "-t", "proof", "#{pane_pid}").strip())

        try:
            ready = event()
            api = ready["api"]
            request("/api/health", None)
            request("/api/services", None, status=401)
            path = "/api/services/demo/"
            confirm = {"confirm": True}
            request(path + "start", observer, confirm, 403)
            request(path + "start", admin, {"confirm": False}, 400)
            request(path + "start", admin, confirm)
            first = request(path + "restart", admin, confirm, key="test-restart")
            pid = first["state"]["runtime"]["pid"]
            request(path + "stop", admin, confirm, 409, key="test-restart")
            require(request("/api/operator/v2/services", observer)["data"]["rows"][0]["running"]
                    == "yes", "missing live observation")
            if args.cli:
                for command in [["instance","status"],["operator","discovery"],["operator","services"],
                                ["operator","detail","demo"],["operator","availability","demo"],["service","list"]]:
                    credential = observer
                    if command == ["operator", "availability", "demo"]:
                        request("/api/operator/v2/services/demo/lifecycle-availability", observer, status=403)
                        result = sp.run([args.cli.resolve(strict=True),"--core-url",api,*command,"--json"],
                                        cwd=tmp, env=dict(HOME=tmp, PATH="", SERVICE_LASSO_CORE_TOKEN=credential),
                                        text=True, capture_output=True, timeout=10)
                        require(result.returncode != 0 and "403" in safe(result.stderr)
                                and not safe(result.stdout).strip(), "observer lifecycle denial missing")
                        credential = admin
                    result = sp.run([args.cli.resolve(strict=True),"--core-url",api,*command,"--json"],
                                    cwd=tmp, env=dict(HOME=tmp, PATH="", SERVICE_LASSO_CORE_TOKEN=credential),
                                    text=True, capture_output=True, timeout=10)
                    safe(result.stderr)
                    require(result.returncode == 0, f"CLI {command} failed")
                    response = json.loads(safe(result.stdout))
                    check_cli(command, response)
                    print("CLI PASS", command)
            tm("new-session", "-d", "-x", "160", "-y", "45", "-c", tmp, "-s", "proof",
               "export PATH=; exec " + shlex.quote(str(tui)) + " --api " + shlex.quote(api) +
               " --token-env SERVICE_LASSO_API_TOKEN")
            before, pane = current(), pane_pid()
            children = [int(v) for f in Path(f"/proc/{proc.pid}/task").glob("*/children")
                        for v in f.read_text().split()]
            require(ready["pid"] in children, "worker ownership unconfirmed")
            with os.fdopen(os.pidfd_open(ready["pid"]), "rb", buffering=0) as handle:
                signal.pidfd_send_signal(handle.fileno(), signal.SIGKILL)
            recovered = event()
            require(recovered["event"] == "recovered" and recovered["epoch"] > ready["epoch"]
                    and recovered["pid"] != ready["pid"], "API was not replaced")
            require(request(path + "restart", admin, confirm, key="test-restart") == first,
                    "receipt changed on replay")
            require(request("/api/services")["services"][0]["lifecycle"]["pid"] == pid,
                    "managed service restarted during worker recovery")
            after = current(before)
            require(pane == pane_pid(), "TUI replaced")
            require(not request(path + "stop", admin, confirm)["state"]["running"], "stop failed")
            print(json.dumps(dict(ready=ready, recovered=recovered, service=pid,
                                  tui=pane, before=before, after=after)))
        finally:
            try:
                tm("kill-server")
            finally:
                proc.stdin.close()
                try:
                    require(proc.wait(timeout=12) == 0, "supervisor failed to close")
                except sp.TimeoutExpired:
                    proc.kill()
                    proc.wait(timeout=10)
                    raise


if __name__ == "__main__":
    main()
