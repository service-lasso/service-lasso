"""Linux signed channel integration. Transient test authority, no public releases."""
import hashlib
import json
import os
from pathlib import Path
import platform
import secrets
import select
import signal
from urllib.error import HTTPError
import subprocess
import sys
import tempfile
import time
from urllib.request import Request, urlopen

from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey
from cryptography.hazmat.primitives.serialization import Encoding, PublicFormat


def check(ok):
    if not ok:
        raise AssertionError("native trial assertion failed")


def main():
    bins = Path(sys.argv[1]).resolve()
    key = Ed25519PrivateKey.generate()
    token = secrets.token_hex(32)
    host = "linux-" + platform.machine()
    with tempfile.TemporaryDirectory() as tmp:
        base = Path(tmp)
        root = base / "installation"
        work = base / "services-root"
        svc = base / "catalog" / "demo"
        for folder in [root, work, svc]:
            folder.mkdir(parents=True, mode=0o700)
        (svc / "service.json").write_text(json.dumps({
            "id": "demo", "name": "Native Demo", "args": ["sleep"],
            "executable": str(bins / "lasso-process-fixture")
        }))
        config = base / "enrollment.json"
        config.write_text(json.dumps(dict(root=str(root), channel="stable", revoked=[],
            keys={"fixture": list(key.public_key().public_bytes(Encoding.Raw, PublicFormat.Raw))})))

        def offer(sequence, data):
            sha = hashlib.sha256(data).hexdigest()
            issued = int(time.time())
            payload = json.dumps(dict(product="service-lasso-core-api", channel="stable",
                sequence=sequence, version=str(sequence), sourceCommit="a"*40,
                repository="service-lasso/service-lasso", host=host, stateSchema=1, protocol=1,
                issued=issued, expires=issued+600, size=len(data), sha256=sha,
                url=f"https://github.com/service-lasso/service-lasso/releases/download/{sequence}/lasso-api-{host}"))
            envelope = dict(key="fixture", payload=payload, signature=list(key.sign(payload.encode())))
            if sequence > 1:
                (root / (sha + ".download")).write_bytes(data)
            temp = root / "incoming"
            temp.write_text(json.dumps(envelope))
            temp.replace(root / ("baseline.json" if sequence == 1 else "offer.json"))
            return sha

        binary = (bins / "lasso-api").read_bytes()
        offer(1, binary)
        command = [bins / "lasso-gateway", work, svc.parent,
                   bins / "lasso-process-custodian", bins / "lasso-api", config]
        proc = subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
            env=dict(PATH="", SERVICE_LASSO_API_TOKEN=token, LASSO_OBSERVER_TOKEN=secrets.token_hex(32)))

        def event(name):
            check(select.select([proc.stdout], [], [], 30)[0])
            line = proc.stdout.readline()
            check(token.encode() not in line)
            value = json.loads(line)
            print(value, flush=True)
            check(value["event"] == name)
            return value

        def request(target, mutate=False):
            req = Request(api + target, headers={"x-service-lasso-admin-token": token,
                          "content-type": "application/json"}, data=b'{"confirm":true}' if mutate else None)
            with urlopen(req, timeout=8) as result:
                return json.load(result)

        try:
            first = event("ready")
            api = first["api"]
            pid = request("/api/services/demo/start", True)["state"]["runtime"]["pid"]
            bad = offer(2, (bins / "examples" / "unstable").read_bytes())
            event("available")
            versions = root / ".service-lasso" / "native-state" / "versions"
            check(not (versions / bad).exists())
            (root / "policy.json").write_text('{"automatic":true}')
            restored = event("rolled_back")
            check(restored["epoch"] >= 3 and restored["pid"] != first["pid"])
            check(request("/api/services")["services"][0]["lifecycle"]["pid"] == pid)
            digest = offer(3, binary + b"second-signed-build")
            event("available")
            changed = event("activated")
            check(changed["epoch"] > restored["epoch"])
            check(request("/api/services")["services"][0]["lifecycle"]["pid"] == pid)
            active = versions / digest
            original = versions / "saved"
            active.rename(original)
            active.write_bytes(binary)
            active.chmod(0o700)
            os.kill(changed["pid"], signal.SIGKILL)
            time.sleep(1.5)
            try:
                request("/api/health")
                raise AssertionError("changed bytes launched")
            except HTTPError as error:
                check(error.code == 503)
            os.kill(pid, 0)
            original.replace(active)
            recovered = event("recovered")
            check(recovered["epoch"] > changed["epoch"])
            for expected in ["recovered", "rolled_back"]:
                os.kill(recovered["pid"], signal.SIGKILL)
                recovered = event(expected)
                check(request("/api/services")["services"][0]["lifecycle"]["pid"] == pid)
            check(Path(f"/proc/{recovered['pid']}/exe").resolve().name == hashlib.sha256(binary).hexdigest())
            check(request("/api/services")["services"][0]["lifecycle"]["pid"] == pid)
            check(not request("/api/services/demo/stop", True)["state"]["running"])
            print("PASS trial rollback, activation, changed-byte refusal and repeated-exit rollback with same managed service", pid)
        finally:
            proc.stdin.close()
            check(proc.wait(timeout=10) == 0)


if __name__ == "__main__":
    main()
