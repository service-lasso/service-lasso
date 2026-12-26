"""Hold real policy decisions until logout completes."""
import concurrent.futures
import http.client
import json
import os
from pathlib import Path
import secrets
import subprocess
import sys
import tempfile
import time
from urllib.parse import urlsplit

if not __debug__ or len(sys.argv) != 2 or os.name != "posix":
    raise SystemExit("requires assertions, POSIX and a trusted binary directory")

binary = Path(sys.argv[1]).resolve(strict=True)
admin = secrets.token_hex(32)
runtime = "/api/operator/v2/runtime/"
auth = "/api/runtime/auth/"

relay = r"""
import os, json, pathlib, subprocess, sys, time
root = pathlib.Path(__file__).parent
with subprocess.Popen([API, *sys.argv[1:]], stdin=subprocess.PIPE,
                      stdout=subprocess.PIPE) as worker:
    def emit(line):
        sys.stdout.buffer.write(line)
        sys.stdout.buffer.flush()

    hello = json.loads(worker.stdout.readline())
    assert hello["pid"] == worker.pid
    hello["pid"] = os.getpid()  # The relay owns the gateway pipe.
    emit(json.dumps(hello).encode() + b"\n")
    for line in sys.stdin.buffer:
        worker.stdin.write(line)
        worker.stdin.flush()
        answer = worker.stdout.readline()
        arm = root / "arm"
        if arm.exists() and json.loads(line).get("target") == arm.read_text():
            arm.unlink()
            (root / "held").touch()
            deadline = time.monotonic() + 2
            while not (root / "release").exists():
                if time.monotonic() >= deadline:
                    raise RuntimeError("logout deadline")
                time.sleep(.005)
        emit(answer)
    worker.stdin.close()
"""


def start():
    global api, gateway
    gateway = subprocess.Popen(
        [binary / "lasso-gateway", root / "workspace", root / "catalog",
         binary / "lasso-process-custodian", root / "relay"],
        cwd=root, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
        env=dict(PATH="", SERVICE_LASSO_API_TOKEN=admin,
                 LASSO_OBSERVER_TOKEN=secrets.token_hex(32)))
    event = json.loads(gateway.stdout.readline(8192))
    assert event["event"] == "ready"
    api = urlsplit(event["api"])


def stop():
    gateway.stdin.close()
    assert gateway.wait(timeout=15) == 0


def request(path, body=None, token=admin, expected=200):
    conn = http.client.HTTPConnection(api.hostname, api.port, timeout=6)
    try:
        headers = {"Content-Type": "application/json"}
        if token:
            headers["Authorization"] = "Bearer " + token
        conn.request("GET" if body is None else "POST", path,
                     None if body is None else json.dumps(body), headers)
        response = conn.getresponse()
        result = json.loads(response.read())
        assert response.status == expected, (path, response.status, expected)
        return result.get("data", result)
    finally:
        conn.close()


def availability(token=admin):
    return request(runtime + "availability?actions=extended", token=token)


def preview(token):
    state = availability(token)
    assert state["startup"]["autostart"] is False
    return dict(actionId="runtime_set_autostart", autostart=True,
                expectedRevision=state["runtimeRevision"])


def execution(token):
    plan = request(runtime + "preview", preview(token), token)
    return dict(actionId=plan["actionId"], planId=plan["planId"],
                expectedRevision=plan["expectedRevision"],
                idempotencyKey=secrets.token_hex(32),
                confirmationId=plan["confirmation"]["id"],
                confirmationResponse=plan["confirmation"]["phraseKey"])


def revoke(action, prepare):
    session = request(auth + "local", dict(method="token", token=admin), None)
    token = session["session"]["token"]
    body = prepare(token)
    path = runtime + action
    (root / "arm").write_text(path)
    with concurrent.futures.ThreadPoolExecutor(1) as pool:
        pending = pool.submit(request, path, body, token, 403)
        deadline = time.monotonic() + 4
        try:
            while not (root / "held").exists():
                if pending.done():
                    pending.result()
                    raise AssertionError("worker reply was never held")
                assert time.monotonic() < deadline
                time.sleep(.005)
            assert request(auth + "logout", {}, token)["ok"]
        finally:
            (root / "release").touch()
        assert pending.result()["error"] == "permission_denied"
    for name in ("held", "release"):
        (root / name).unlink()
    assert availability()["startup"]["autostart"] is False


os.umask(0o077)
with tempfile.TemporaryDirectory(prefix="session-fleet-") as directory:
    root = Path(directory).resolve()
    for name in ("workspace", "catalog"):
        (root / name).mkdir()
    script = root / "relay"
    script.write_text(f"#!{sys.executable}\nAPI = {str(binary / 'lasso-api')!r}\n" + relay)
    script.chmod(0o700)
    start()
    try:
        revoke("execute", execution)
        revoke("preview", preview)
    finally:
        stop()
    start()
    try:
        assert availability()["startup"]["autostart"] is False
        assert request(runtime + "execute", execution(admin))["kind"] == "accepted"
        assert availability()["startup"]["autostart"] is True
    finally:
        stop()
print("Fleet logout during preview and execution, reopen and direct control passed")
