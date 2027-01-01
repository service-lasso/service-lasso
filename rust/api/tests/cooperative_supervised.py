"""Isolated command workflow, descendant, restart and prior-reader evidence."""

import hashlib
import http.client
import json
import os
import queue
import re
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
admin, observer = (secrets.token_hex(32) for _ in range(2))
private = secrets.token_hex(24)
owner = None
first_key = secrets.token_bytes(32)
second_key = secrets.token_bytes(32)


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
actions["abort"]["schedules"] = {
    "minute": {"cron": "* * * * * *", "enabled": True},
    "future": {"cron": "0 0 29 2 *", "enabled": True},
    "off": {"cron": "* * * * *", "enabled": False},
}
manifest = {"id": "demo", "name": "Demo", "executable": program, "actions": actions}
file = folder / "service.json"
file.write_text(json.dumps(manifest))
body = {"confirm": True}


def launch(resume=False):
    global owner, api
    env = {k: os.environ[k] for k in ("SystemRoot", "TEMP", "TMP") if k in os.environ}
    env.update(PATH="", SERVICE_LASSO_API_TOKEN=admin, LASSO_OBSERVER_TOKEN=observer, LASSO_SUPERVISED_HTTP="resume-v1" if resume else "start-v1")
    owner = subprocess.Popen(
        [tool("gateway"), work, catalog, tool("process-custodian"), tool("api")],
        env=env,
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        cwd=root,
    )
    owner.stdin.write(second_key + first_key if resume else first_key)
    owner.stdin.flush()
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


def live_snapshot(directory):
    """Compare all durable bytes; Windows cannot read held zero-byte leases."""
    result = {}
    for path in directory.rglob("*"):
        relative = path.relative_to(directory).as_posix()
        if path.is_dir():
            result[relative] = ("directory",)
            continue
        try:
            result[relative] = ("bytes", path.read_bytes())
        except PermissionError:
            permitted = (relative in ("lease", "workflows/owner.lock") or
                         re.fullmatch(r"worker-guard-[0-9a-f]{64}", relative) is not None)
            if os.name != "nt" or not permitted:
                raise
            stat = path.stat()
            assert stat.st_size == 0
            result[relative] = ("locked-empty", stat.st_dev, stat.st_ino, stat.st_size,
                                stat.st_mtime_ns, stat.st_ctime_ns)
    return result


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
    previous = Path(sys.argv[2]).resolve(strict=True) if len(sys.argv) == 3 else None
    saved = root / "previous-workspace"
    subprocess.run([bin_dir / ("state-fixture.exe" if os.name == "nt" else "state-fixture"), work, "create"], check=True, stdout=subprocess.DEVNULL)
    if previous:
        current_bin = bin_dir
        bin_dir = previous
        launch()
        stop()
        shutil.copytree(work, saved)
        bin_dir = current_bin
    launch()
    submit("serial", "bad", token=observer, status=403)
    request(
        prefix + "services/demo/actions/serial/runs",
        "unsupported",
        dict(body, payload={"private": private}),
        status=409,
    )
    first = submit("serial", "chain", status=202)["runId"]
    assert submit("serial", "chain", status=202)["runId"] == first
    until(lambda: view(first)["status"] == "succeeded")
    state = work / ".service-lasso/native-state"
    (effects,) = (state / "services/run/demo").glob("*/data/effects")
    assert effects.read_bytes() == b"x"
    ledger = state / "workflows/ledger.json"
    snapshot = ledger.read_bytes()
    route = prefix + "services/demo/actions/abort/runs"
    request(route, "off", dict(body, scheduleId="off"), status=409)
    request(route, "spoof", dict(body, source="scheduler"), status=409)
    later = request(route, "later", dict(body, scheduleId="future"), status=202)[
        "runId"
    ]
    assert view(later)["status"] == "pending"
    request(prefix + later + "/cancel", data=body, status=202)
    assert view(later)["status"] == "cancelled" and not listening()
    wait = request(route, "wait", dict(body, scheduleId="minute"), status=202)["runId"]
    assert (
        request(route, "again", dict(body, scheduleId="minute"), status=202)["runId"]
        == wait
    )
    assert view(wait)["metadata"]["workflowId"] == "demo.abort.minute"
    until(listening)
    assert view(wait)["tasks"][1]["status"] == "pending"
    request(route, data=dict(body, scheduleId="minute"), status=409)
    assert request(route, "another-key", dict(body, scheduleId="minute"), status=202)["runId"] == wait
    request("/api/health")
    request(prefix + wait + "/cancel", data=body, status=202)
    until(lambda: view(wait)["status"] == "cancelled")
    assert not listening() and effects.read_bytes() == b"x"
    revoked = submit("abort", "revoke", status=202)["runId"]
    until(listening)
    old = file.read_bytes()
    file.write_text(json.dumps(dict(manifest, name="Revoked")))
    until(lambda: view(revoked)["status"] == "failed")
    assert not listening() and effects.read_bytes() == b"x"
    file.write_bytes(old)
    stop()
    current = ledger.read_bytes()
    for broken in (snapshot, None):
        if broken is None:
            ledger.unlink()
        else:
            ledger.write_bytes(broken)
        env = {
            "PATH": "",
            "SERVICE_LASSO_API_TOKEN": admin,
            "LASSO_OBSERVER_TOKEN": observer,
        }
        for k in ("SystemRoot", "TEMP", "TMP"):
            if k in os.environ:
                env[k] = os.environ[k]
        check = subprocess.run(
            [tool("gateway"), work, catalog, tool("process-custodian"), tool("api")],
            env=env,
            cwd=root,
            input=b"",
            capture_output=True,
            timeout=12,
        )
        assert (
            check.returncode
            and b'"ready"' not in check.stdout
            and (b"coverage mismatch" in check.stderr or b"workflow_storage" in check.stderr)
        ), check.stderr
    ledger.write_bytes(current)
    ledger.chmod(0o600)
    # Linked command coverage must not create missing workflow custody paths.
    for missing in (ledger.parent / "owner.lock", ledger.parent):
        held = root / "temporarily-held"
        missing.rename(held)
        def tree():
            return {str(p.relative_to(work)): (None if p.is_dir() else p.read_bytes()) for p in work.rglob("*")}
        before = tree()
        check = subprocess.run([tool("gateway"), work, catalog, tool("process-custodian"), tool("api")], env=env, cwd=root, input=b"", capture_output=True, timeout=12)
        assert check.returncode and b'"ready"' not in check.stdout
        assert tree() == before and not missing.exists()
        held.rename(missing)
    if previous:
        bin_dir = previous
        check = subprocess.run(
            [tool("gateway"), work, catalog, tool("process-custodian"), tool("api")],
            env=env,
            cwd=root,
            input=b"",
            capture_output=True,
            timeout=12,
        )
        assert check.returncode and b'"ready"' not in check.stdout, check.stderr
        assert ledger.read_bytes() == current
        bin_dir = current_bin
    launch()
    assert submit("serial", "chain", status=202)["runId"] == first
    lost = submit("abort", "lost", status=202)["runId"]
    until(listening)
    stop(crash=True)
    until(lambda: not listening())
    # A direct crash leaves the native-instance locator. The current owner
    # requires supervised continuation and refuses direct reopen unchanged.
    before = {str(p.relative_to(work)): p.read_bytes() for p in work.rglob("*") if p.is_file()}
    check = subprocess.run([tool("gateway"), work, catalog, tool("process-custodian"), tool("api")], env=env, cwd=root, input=b"", capture_output=True, timeout=12)
    assert check.returncode and b'"ready"' not in check.stdout and b"legacy state requires migration" in check.stderr
    assert {str(p.relative_to(work)): p.read_bytes() for p in work.rglob("*") if p.is_file()} == before
    assert not listening() and effects.read_bytes() == b"x"
    launch(resume=True)
    assert view(lost)["error"] == "interrupted_effect"
    durable_before = live_snapshot(state)
    assert submit("abort", "lost", status=202)["runId"] == lost
    submit("abort", "different", status=409)
    request(prefix + "services/demo/actions/abort/runs", "lost", dict(body, params={"different": True}), status=409)
    submit("abort", "lost", token=observer, status=403)
    assert live_snapshot(state) == durable_before
    time.sleep(0.7)
    assert not listening() and effects.read_bytes() == b"x"
    stop(uncertain=True)
    for relative, evidence in durable_before.items():
        if evidence[0] == "locked-empty":
            path = state / relative
            if path.exists():
                assert path.read_bytes() == b""
            else:
                # The worker guard can be retired by the owner's shutdown.
                assert re.fullmatch(r"worker-guard-[0-9a-f]{64}", relative)
    if previous:
        work.rename(root / "post-migration")
        saved.rename(work)
        bin_dir = previous
        launch()
        request("/api/health")
        stop()
    shutil.rmtree(root)
    print(
        json.dumps(
            {
                "ok": True,
                "schedule": True,
                "pendingCancel": True,
                "revocation": True,
                "previousReaderAndRestore": bool(previous),
                "dependentEffects": 1,
                "cancelledTree": True,
                "ownerLossDirectReopenRefused": True,
                "supervisedContinuation": True,
                "priorLedgerRefused": True,
                "missingLedgerRefused": True,
            }
        )
    )
except BaseException:
    if owner is not None and owner.poll() is None:
        owner.stdin.close()
        owner.wait(timeout=25)
    print("Retained fixture", root, file=sys.stderr)
    raise
