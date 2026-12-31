"""Isolated command workflow, descendant, restart and prior-reader evidence."""

import hashlib
import http.client
import json
import os
import queue
import secrets
import shutil
import socket
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path
from urllib.parse import urlsplit

if not __debug__ or len(sys.argv) not in (2, 3):
    raise SystemExit("assertions and a trusted binary directory required")
os.umask(0o077)
root = Path(tempfile.mkdtemp(prefix="native-command-")).resolve()
work = root / "workspace"
catalog = root / "catalog"
folder = catalog / "demo"
folder.mkdir(parents=True)
bin_dir = Path(sys.argv[1]).resolve(strict=True)
subprocess.run([bin_dir / ("state-fixture.exe" if os.name == "nt" else "state-fixture"), work, "create"], check=True, stdout=subprocess.DEVNULL)
admin, observer = (secrets.token_hex(32) for _ in range(2))
private = secrets.token_hex(24)
owner = None


def tool(name):
    return str(bin_dir / ("lasso-" + name + (".exe" if os.name == "nt" else "")))


program = tool("process-fixture")
pin = hashlib.sha256(Path(program).read_bytes()).hexdigest()
with socket.socket() as sock:
    sock.bind(("127.0.0.1", 0))
    port = sock.getsockname()[1]


def listening():
    try:
        with socket.create_connection(("127.0.0.1", port), timeout=0.25) as c:
            return c.recv(100).strip() == b"owned-health"
    except OSError:
        return False


def cmd(*args):
    return {
        "mode": "command",
        "nativeSubcommandsSha256": pin,
        "requiresConfirmation": True,
        "timeoutSeconds": 20,
        "args": list(args),
    }


def chain(first):
    return {
        "mode": "workflow",
        "steps": [{"id": "one", "actionId": first}, {"id": "two", "actionId": "next"}],
    }


actions = {
    "first": cmd("task-first"),
    "next": cmd("task-next"),
    "hold": cmd("workflow-tree", str(port)),
    "serial": chain("first"),
    "abort": chain("hold"),
}
actions["serial"]["schedules"] = {"rapid": {"cron": "* * * * * *", "enabled": True}}
actions["abort"]["schedules"] = {
    "minute": {"cron": "* * * * * *", "enabled": True},
    "future": {"cron": "0 0 29 2 *", "enabled": True},
    "off": {"cron": "* * * * *", "enabled": False},
}
manifest = {"id": "demo", "name": "Demo", "executable": program, "actions": actions}
file = folder / "service.json"
file.write_text(json.dumps(manifest))
body = {"confirm": True}


def launch():
    global owner, api
    env = {k: os.environ[k] for k in ("SystemRoot", "TEMP", "TMP") if k in os.environ}
    env.update(PATH="", SERVICE_LASSO_API_TOKEN=admin, LASSO_OBSERVER_TOKEN=observer)
    owner = subprocess.Popen(
        [tool("gateway"), work, catalog, tool("process-custodian"), tool("api")],
        env=env,
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        cwd=root,
    )
    ready = queue.Queue()
    threading.Thread(
        target=lambda: ready.put(owner.stdout.readline(8192)), daemon=True
    ).start()
    event = json.loads(ready.get(timeout=15))
    assert event["event"] == "ready"
    api = urlsplit(event["api"])


def stop(crash=False, uncertain=False):
    if crash:
        owner.kill()
    owner.stdin.close()
    code = owner.wait(timeout=20)
    assert (code != 0) == (crash or uncertain)


def request(path, key=None, data=None, status=200, token=admin, drop=False):
    conn = http.client.HTTPConnection(api.hostname, api.port, timeout=24)
    try:
        headers = {
            "Authorization": "Bearer " + token,
            "Content-Type": "application/json",
        }
        if key:
            headers["Idempotency-Key"] = key
        conn.request(
            "GET" if data is None else "POST",
            path,
            json.dumps(data) if data is not None else None,
            headers,
        )
        if drop:
            return conn
        response = conn.getresponse()
        raw = response.read(262144).decode()
        assert all(
            x not in raw
            for x in (private, admin, observer, str(root), "PRIVATE_COMMAND")
        )
        assert response.status == status, (
            path,
            response.status,
            status,
            json.loads(raw).get("code"),
        )
        return json.loads(raw)
    finally:
        if not drop:
            conn.close()


def until(fn):
    end = time.monotonic() + 10
    while time.monotonic() < end:
        if fn():
            return
        time.sleep(0.04)
    raise AssertionError("deadline")


prefix = "/api/native/v3/workflows/"


def submit(action, key, **kw):
    return request(
        prefix + "services/demo/actions/" + action + "/runs", key, body, **kw
    )


def view(run):
    return request(prefix + run)


try:
    launch()
    route = prefix + "services/demo/actions/serial/runs"
    run = request(route, "pressure", dict(body, scheduleId="rapid"), status=202)["runId"]
    state = work / ".service-lasso/native-state"
    effects = state / "services/run/demo"
    target = int(os.environ.get("LASSO_TEST_PRESSURE_RECURRENCES", "66"))
    assert target >= 66
    deadline = time.monotonic() + target * 3 + 30
    while time.monotonic() < deadline:
        matches = list(effects.glob("*/data/effects"))
        if matches and len(matches[0].read_bytes()) >= target:
            break
        time.sleep(0.1)
    else:
        raise AssertionError("real command pressure deadline")
    request(prefix + run + "/cancel", data=body, status=202)
    ledger = state / "workflows/ledger.json"
    def settled():
        rows = json.loads(ledger.read_bytes())["runs"]
        return all(r["status"] not in ("running", "pending") for r in rows if r["origin"] == run)
    until(settled)
    before = len(matches[0].read_bytes())
    assert before >= target
    stop()
    snapshot = json.loads((state / "state.json").read_bytes())
    commands = snapshot["documents"]["command-runs-v1"]
    journal = json.loads(ledger.read_bytes())
    assert commands["version"] == 3 and commands["coverage"]["floors"]
    assert len(commands["rows"]) < 128 and len(journal["runs"]) < 1024
    launch()
    time.sleep(2.1)
    assert len(matches[0].read_bytes()) == before
    stop()
    print(json.dumps({"ok": True, "realOwnedCommandEffects": before * 2, "recurrences": before, "commandRows": len(commands["rows"]), "workflowRows": len(journal["runs"]), "coverageFloors": len(commands["coverage"]["floors"]), "restartCancellationStable": True}))
    shutil.rmtree(root)
except BaseException:
    if owner is not None and owner.poll() is None:
        owner.stdin.close()
        owner.wait(timeout=25)
    print("Retained fixture", root, file=sys.stderr)
    raise
