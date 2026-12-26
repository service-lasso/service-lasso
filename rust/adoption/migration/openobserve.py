"""Stopped local-mode disk rehearsal using only generated data and the pinned release."""
import base64
import fcntl
import json
import atexit
import os
from pathlib import Path
import secrets
import shutil
import signal
import socket
import subprocess
import sys
import tempfile
import time
from urllib.request import Request, build_opener, ProxyHandler, HTTPRedirectHandler

if not __debug__ or sys.platform != "linux" or len(sys.argv) != 2:
    raise SystemExit("requires Linux, assertions and a trusted binary directory")
os.umask(0o077)
bins = Path(sys.argv[1]).resolve(strict=True)
root = Path(tempfile.mkdtemp(prefix="lasso-migration-"))
stage = "acquisition"


def retained():
    print(json.dumps(dict(ok=False, failed=stage, retained=str(root))), file=sys.stderr)


atexit.register(retained)
(root / "REHEARSAL").write_text("generated-only-v1\n")
lease = (root / "store.lock").open("xb")
program = Path(subprocess.check_output(
    [bins / "examples/migration_store", root, "openobserve"],
    timeout=180, env={"PATH": ""}, text=True).strip())
email = "test@service-lasso.local"
password = secrets.token_hex(24)
auth = base64.b64encode(f"{email}:{password}".encode()).decode()
class NoRedirect(HTTPRedirectHandler):
    def redirect_request(self, *args):
        raise RuntimeError("unexpected redirect")


opener = build_opener(ProxyHandler({}), NoRedirect())
started = time.time_ns() // 1000 - 60_000_000


def transfer(stage, denial=None):
    proc = subprocess.run([bins / "lasso-migration-rehearsal", root, stage],
                          timeout=60, capture_output=True, env={"PATH": ""})
    if denial:
        assert proc.returncode == 1 and denial.encode() in proc.stderr, "unexpected refusal"
    else:
        assert proc.returncode == 0, "store transfer failed"
        receipt = json.loads(proc.stdout)
        assert receipt["ok"] and receipt["files"] > 0


def exercise(folder, expected, append=None):
    with socket.socket() as http, socket.socket() as grpc:
        for sock in [http, grpc]:
            sock.bind(("127.0.0.1", 0))
        port, rpc = http.getsockname()[1], grpc.getsockname()[1]
    env = dict(PATH="", HOME=str(root), ZO_DATA_DIR=str(folder) + "/",
               ZO_LOCAL_MODE="true", ZO_LOCAL_MODE_STORAGE="disk",
               ZO_ROOT_USER_EMAIL=email, ZO_ROOT_USER_PASSWORD=password,
               ZO_HTTP_ADDR="127.0.0.1", ZO_HTTP_PORT=str(port),
               ZO_GRPC_ADDR="127.0.0.1", ZO_GRPC_PORT=str(rpc),
               ZO_TELEMETRY="false", ZO_USAGE_REPORTING_ENABLED="false",
               ZO_COMPACT_ENABLED="false", ZO_MEMORY_CACHE_ENABLED="false",
               ZO_DISK_CACHE_ENABLED="false", ZO_WEB_ENABLED="false",
               ZO_HTTP_WORKER_NUM="2", ZO_GRPC_WORKER_NUM="2")
    fcntl.flock(lease, fcntl.LOCK_EX | fcntl.LOCK_NB)
    proc = subprocess.Popen([program], cwd=root, env=env, stdin=subprocess.DEVNULL,
                            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                            pass_fds=(lease.fileno(),))

    def request(route, data=None):
        assert proc.poll() is None
        body = None if data is None else json.dumps(data).encode()
        req = Request(f"http://127.0.0.1:{port}/" + route, body,
                      {"Authorization": "Basic " + auth, "Content-Type": "application/json"})
        with opener.open(req, timeout=6) as res:
            assert res.status == 200
            return json.load(res)

    try:
        for _ in range(200):
            try:
                if request("healthz").get("status") == "ok":
                    break
            except OSError:
                time.sleep(.1)
        else:
            raise RuntimeError("readiness deadline")
        transfer("observe-import", "store owner active")
        def verify(markers):
            for _ in range(30):
                result = request("api/default/_search", {"query": {
                    "sql": "SELECT marker FROM rehearsal", "start_time": started,
                    "end_time": time.time_ns() // 1000, "size": 10}})
                if sorted(row["marker"] for row in result["hits"]) == sorted(markers):
                    return
                time.sleep(.2)
            raise RuntimeError("stored records differ")

        if append and len(expected) > 1:
            verify(expected[:-1])
        if append:
            reply = request("api/default/rehearsal/_json", [{"marker": append}])
            assert reply["status"][0]["successful"] == 1
        verify(expected)
    finally:
        if proc.poll() is None:
            proc.send_signal(signal.SIGTERM)
        try:
            status = proc.wait(timeout=35)
        except subprocess.TimeoutExpired:
            proc.kill()
            proc.wait(timeout=5)
            raise
        assert status == 0, "owner did not shut down cleanly"
        fcntl.flock(lease, fcntl.LOCK_UN)


old, new = secrets.token_hex(16), secrets.token_hex(16)
legacy = root / "legacy"
stage = "legacy-owner"
legacy.mkdir()
exercise(legacy, [old], old)
link = legacy / "redirect"
link.symlink_to(root)
transfer("observe-import", "redirected member")
link.unlink()
db = legacy / "db" / "metadata.sqlite"
db.rename(legacy / "moved")
transfer("observe-import", "incomplete store")
db.write_bytes(b"x" * 16)
transfer("observe-import", "invalid metadata")
db.unlink()
(legacy / "moved").rename(db)
(root / "native").mkdir()
transfer("observe-import", "occupied destination")
(root / "native").rmdir()
stage = "import"
transfer("observe-import")
stage = "native-owner"
exercise(root / "native", [old, new], new)
drift = legacy / "changed"
drift.write_bytes(b"changed")
transfer("observe-return", "source or backup drift")
drift.unlink()
stage = "rollback"
transfer("observe-return")
stage = "previous-reader"
exercise(root / "return", [old, new])
lease.close()
stage = "cleanup"
shutil.rmtree(root)
atexit.unregister(retained)
print(json.dumps(dict(ok=True, schema="openobserve.local.disk", imported=1,
                      returned=2, previousOwnerReadback=True, refusals=8, qualified=False)))
