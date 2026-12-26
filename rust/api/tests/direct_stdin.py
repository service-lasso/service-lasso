"""Real native stdin admission, browser logout, custody and audit privacy."""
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

if not __debug__ or len(sys.argv) != 2 or sys.platform != "linux":
    raise SystemExit("requires Linux, assertions and a trusted binary directory")
binary = Path(sys.argv[1]).resolve(strict=True)
admin, observer = (secrets.token_hex(32) for _ in range(2))
private = secrets.token_hex(24) + "🌐"
base = "/api/services/demo/"
info = "/api/services/log-info?service=demo"


def request(path, body=None, token=admin, expected=200):
    conn = http.client.HTTPConnection(api.hostname, api.port, timeout=8)
    try:
        headers = {"Content-Type": "application/json"}
        if token:
            headers["Authorization"] = "Bearer " + token
        conn.request("GET" if body is None else "POST", path,
                     None if body is None else json.dumps(body), headers)
        response = conn.getresponse()
        raw = response.read()
        assert all(value.encode() not in raw for value in (admin, observer, private))
        assert response.status in (expected if isinstance(expected, tuple) else (expected,)), (path, response.status, expected)
        return json.loads(raw)
    finally:
        conn.close()


def launch():
    global gateway, api
    gateway = subprocess.Popen(
        [binary / "lasso-gateway", root / "workspace", root / "catalog",
         binary / "lasso-process-custodian", binary / "lasso-api"],
        cwd=root, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
        env=dict(PATH="", SERVICE_LASSO_API_TOKEN=admin, LASSO_OBSERVER_TOKEN=observer))
    event = json.loads(gateway.stdout.readline(8192))
    assert event["event"] == "ready"
    api = urlsplit(event["api"])


def received(sizes):
    deadline = time.monotonic() + 3
    while time.monotonic() < deadline:
        if marker.exists() and marker.read_text().splitlines() == sizes:
            return
        time.sleep(.01)
    raise AssertionError("unexpected child input lengths")


def close():
    gateway.stdin.close()
    assert gateway.wait(timeout=15) == 0


os.umask(0o077)
with tempfile.TemporaryDirectory(prefix="native-direct-") as directory:
    root = Path(directory).resolve()
    (root / "workspace").mkdir()
    service = root / "catalog/demo"
    service.mkdir(parents=True)
    marker = root / "lengths"
    gate = root / "hold"
    manifest = dict(id="demo", name="Demo", executable=str(binary / "lasso-process-fixture"),
                    args=["direct-read", str(marker), str(gate)], stdin=dict(enabled=True, provider="direct"))
    (service / "service.json").write_text(json.dumps(manifest))
    data = dict(input=private, stream="stdin")
    confirm = dict(confirm=True)
    launch()
    try:
        assert not request(info)["stdin"]["available"]
        request(base + "stdin", data, expected=409)
        request(base + "start", confirm)
        state = request(info, token=observer)
        assert state["stdin"] == state["capabilities"]["stdin"] == dict(
            available=True, policy="allowed", provider="direct")
        request(base + "stdin", data, None, 401)
        request(base + "stdin", data, observer, 403)
        for bad in ({}, dict(input=0), dict(input="x\0"), dict(input="\ufeff"),
                    dict(input="🌐" * 1025), dict(input="x", stream="stderr")):
            request(base + "stdin", bad, expected=400)
        session = request("/api/runtime/auth/local", dict(method="token", token=admin), None)
        token = session["session"]["token"]
        receipt = request(base + "stdin", data, token)
        assert receipt["accepted"] and receipt["auditId"].startswith("native-effect-")
        received(["53"])
        request("/api/runtime/auth/logout", {}, token)
        request(base + "stdin", data, token, 401)
        request(base + "restart", confirm)
        assert request(base + "stdin", dict(input="a\n"))["accepted"]
        received(["53", "2"])
        request(base + "stop", confirm)
        assert not request(info)["stdin"]["available"]
        request(base + "stdin", data, expected=409)
        gate.touch()
        request(base + "start", confirm)
        sizes = ["53", "2"]
        for _ in range(64):
            result = request(base + "stdin", dict(input="x" * 2048), expected=(200, 409))
            if not result.get("accepted"):
                assert result["error"] == "stdin_unavailable"
                break
            sizes.append("2049")
        else:
            raise AssertionError("did not reach pressure")
        assert request(info)["stdin"]["available"]
        gate.unlink()
        received(sizes)
        assert request(base + "stdin", data)["accepted"]
        received(sizes + ["53"])
        for _ in range(33):
            assert request(base + "stdin", dict(input="a"))["accepted"]
        received(sizes + ["53"] + ["2"] * 33)
        request(base + "stop", confirm)
    finally:
        close()
    launch()
    try:
        assert not request(info)["stdin"]["available"]
    finally:
        close()
    from offline_history import prove
    prove(binary, root / "workspace")
    blobs = [p.read_bytes() for p in (root / "workspace").rglob("*") if p.is_file()]
    def receipts(value):
        if isinstance(value, dict):
            if value.get("action") == "service.stdin.write" and value.get("ok") is True:
                yield value["metadata"]
            for item in value.values():
                yield from receipts(item)
        elif isinstance(value, list):
            for item in value:
                yield from receipts(item)

    found = []
    for blob in blobs:
        try:
            found.extend(receipts(json.loads(blob)))
        except (ValueError, UnicodeError):
            pass
    for size, appended in [(53, True), (2, False)]:
        assert dict(byteLength=size, newlineAppended=appended, policy="allowed",
                    provider="direct") in found, "missing durable input receipt"
    assert any(b"service.stdin.write" in b for b in blobs)
    assert all(private.encode() not in b for b in blobs)
print("Direct stdin access, delivery receipts, restart, logout, reopen and privacy passed")
