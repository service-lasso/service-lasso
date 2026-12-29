"""Linux catalog Echo event-store rehearsal. No user-supplied workspace."""
from contextlib import contextmanager
from hashlib import sha256
import json
import echo_inventory
import os
from pathlib import Path
import secrets
import select
import shutil
import socket
import sqlite3
import subprocess as sp
import sys
import tempfile
import time
from urllib.request import Request, urlopen

if not __debug__ or sys.platform != "linux":
    raise SystemExit("requires Linux with assertions")
os.umask(0o077)
bins = Path(sys.argv[1]).resolve(strict=True)
root = Path(tempfile.mkdtemp(prefix="lasso-migration-"))
source = Path(__file__).resolve().parents[3]
manifest = json.loads((source / "services/echo-service/service.json").read_text())
native = root / "native"
legacy = root / "legacy"
restored = root / "return"
admin = secrets.token_hex(32)
catalog = root / "catalog"
pin = "f113b0fcfcd6d8474906c4ca2e7b57eae9563f0f1353b6c6a9fee6a348b29445"


def request(url, payload=None, owner=False):
    headers = {"Content-Type": "application/json"}
    if owner:
        headers["Authorization"] = "Bearer " + admin
    data = json.dumps(payload).encode() if payload is not None else None
    with urlopen(Request(url, data, headers), timeout=90) as res:
        assert res.status == 200
        return json.load(res)


def migrate(command, rejected=None):
    task = sp.run([bins / "lasso-migration-rehearsal", root, command],
                  capture_output=True, env={"PATH": ""}, timeout=12)
    if rejected:
        assert task.returncode == 1 and rejected in task.stderr.decode(), "wrong refusal"
        return
    if task.returncode:
        raise RuntimeError(task.stderr.decode()[:400])
    return json.loads(task.stdout)


def close(proc):
    try:
        return proc.wait(timeout=20)
    except sp.TimeoutExpired:
        proc.kill()
        proc.wait(timeout=10)
        raise


@contextmanager
def gateway():
    proc = sp.Popen([bins / "lasso-gateway", native, catalog,
                     bins / "lasso-process-custodian", bins / "lasso-api"],
                    cwd=root, stdin=sp.PIPE, stdout=sp.PIPE,
                    env={"PATH": "", "SERVICE_LASSO_API_TOKEN": admin,
                         "LASSO_TRIAL_ECHO_OBSERVATION": "1", "LASSO_OBSERVER_TOKEN": secrets.token_hex(32)})
    try:
        assert select.select([proc.stdout], [], [], 12)[0]
        base = json.loads(proc.stdout.readline())["api"]
        def call(action):
            return request(base + "/api/services/echo-service/" + action,
                           {"confirm": True}, True)["state"]
        yield call
    finally:
        proc.stdin.close()
        assert close(proc) == 0


def events():
    return [r["detail"] for r in request(url + "/sqlite")["events"]]


def write(marker):
    assert request(url + "/action/write-sqlite", {"message": marker})["ok"]
    assert marker in events()


import echo_snapshot

def previous(folder, marker, replay=False):
    assert not (folder/"state.json").exists()
    env = dict(PATH="", ECHO_PORT=str(ports["service"]),
               ECHO_HTTP_HEALTH_PORT=str(ports["health"]),
               ECHO_TCP_PORT=str(ports["tcp_health"]), ECHO_DB_PATH="./echo.sqlite",
               ECHO_LOG_PATH="./echo.log", ECHO_STATE_PATH="./state.json")
    proc = sp.Popen([program], cwd=folder, env=env, stdout=sp.DEVNULL, stderr=sp.DEVNULL)
    try:
        for _ in range(100):
            assert proc.poll() is None
            try:
                events()
                break
            except OSError:
                time.sleep(.05)
        else:
            raise TimeoutError("previous owner failed readiness")
        echo_snapshot.observe(folder, request, url, proc.pid)
        if replay:
            assert marker in events() and second in events()
        else:
            write(marker)
    finally:
        proc.terminate()
        assert close(proc) in (0, -15)


try:
    (root / "REHEARSAL").write_text("generated-only-v1\n")
    for folder in [legacy, native, restored, root / "backup", catalog / "echo-service"]:
        folder.mkdir(mode=0o700, parents=True)
    held = [socket.socket() for _ in manifest["ports"]]
    ports = manifest["ports"]
    for key, sock in zip(ports, held):
        sock.bind(("127.0.0.1", 0))
        ports[key] = sock.getsockname()[1]
    inventory = {}
    for path in sorted((source / "services").glob("*/service.json")):
        item = json.loads(path.read_bytes())
        for key, val in item.get("env", {}).items():
            if isinstance(val, str) and (val.endswith(".sqlite") or key.endswith(("_DATA_DIR", "_STATE_PATH")) or "SERVICE_DATA_PATH" in val):
                inventory.setdefault(item["id"], []).append(key)
    assert sorted(k for k in inventory if "ECHO_DB_PATH" in inventory[k]) == ["echo-service", "echo-tui"]
    assert manifest["env"]["ECHO_DB_PATH"] == "./runtime/echo.sqlite"
    selection = manifest["artifact"]["platforms"]["linux"]
    selection["sha256"] = pin
    (catalog / "echo-service/service.json").write_text(json.dumps(manifest))
    for sock in held:
        sock.close()
    url = "http://127.0.0.1:" + str(ports["service"])
    with gateway() as call:
        assert call("install")["sha256"] == pin
        assert call("config")["configured"]
    program, = native.glob(".service-lasso/native-state/services/artifacts/*/payload/echo-service")
    first, second = secrets.token_hex(16), secrets.token_hex(16)
    previous(legacy, first)
    original_state = echo_snapshot.capture_legacy(root, migrate)
    db = legacy / "echo.sqlite"
    original = db.read_bytes()
    db.write_bytes(b"invalid database")
    migrate("echo-import", "file is not a database")
    db.write_bytes(original)
    sidecar = legacy / "echo.sqlite-wal"
    sidecar.touch()
    migrate("echo-import", "pending database sidecar")
    sidecar.unlink()
    db.unlink()
    db.symlink_to(root / "REHEARSAL")
    migrate("echo-import", "redirected member")
    db.unlink()
    db.write_bytes(original)
    conn = sqlite3.connect(db)
    conn.execute("BEGIN IMMEDIATE")
    migrate("echo-import", "database is locked")
    conn.rollback()
    conn.execute("CREATE TABLE unknown (id INTEGER)")
    conn.close()
    migrate("echo-import", "unsupported Echo schema")
    db.write_bytes(original)
    assert not (root / "backup/echo.sqlite").exists()
    runtime, = native.glob(".service-lasso/native-state/services/run/echo-service/*/runtime")
    controls = echo_inventory.challenge(migrate, "echo-import", legacy, root / "backup", runtime, False)
    imported = migrate("echo-import")
    assert migrate("echo-import") == imported
    assert imported["digest"] == sha256(original).hexdigest()
    with gateway() as call:
        runtime, = native.glob(".service-lasso/native-state/services/run/echo-service/*/runtime")
        assert not (runtime / "state.json").exists()
        started = call("start")
        assert started["healthy"]
        migrate("archive-echo-native", "workspace lease is already held")
        echo_snapshot.observe(runtime, request, url, started["pid"])
        assert first in events()
        migrate("echo-return", "workspace lease is already held")
        write(second)
        assert not call("stop")["running"]
    echo_snapshot.capture_native(root, migrate, original_state, runtime)
    backup = root / "backup/echo.sqlite"
    controls += echo_inventory.challenge(migrate, "echo-return", runtime, root / "backup", restored, True)
    backup.write_bytes(b"changed")
    migrate("echo-return", "source or backup drift")
    backup.write_bytes(original)
    returned = migrate("echo-return")
    assert returned["restored"] > imported["imported"]
    previous(restored, first, True)
    assert db.read_bytes() == backup.read_bytes() == original
    print(json.dumps(dict(ok=True, schema="echo.events", imported=imported,
                          returned=returned, previousOwnerReadback=True, inventoryRefusals=controls, retiredSnapshots=2, snapshotRefusals=4, refusals=7,
                          declarations=inventory, supported=["echo-service/ECHO_DB_PATH"],
                          qualified=False)))
except BaseException:
    print("Retained failed database rehearsal", root, file=sys.stderr)
    raise
else:
    shutil.rmtree(root)
