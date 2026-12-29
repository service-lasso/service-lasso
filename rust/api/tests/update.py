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
    check(len(sys.argv) in (2, 4))
    bins = Path(sys.argv[1]).resolve()
    key = Ed25519PrivateKey.generate()
    token = secrets.token_hex(32)
    reader = secrets.token_hex(32)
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
            env=dict(PATH="", SERVICE_LASSO_API_TOKEN=token, LASSO_MCP_READ_TOKEN=reader, LASSO_OBSERVER_TOKEN=secrets.token_hex(32)))

        client = None
        operators = None
        receipts = []

        def probe(stage):
            client.stdin.write(json.dumps(stage).encode() + b"\n")
            client.stdin.flush()
            check(select.select([client.stdout], [], [], 15)[0])
            reply = json.loads(client.stdout.readline())
            check(reply == dict(stage=stage, api=True, mcp=True))
            if operators is not None:
                operators.probe(stage)
            receipts.append(stage)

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
            client = subprocess.Popen(["node", Path(__file__).with_name("update-client.mjs")],
                stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
            client.stdin.write(json.dumps(dict(api=api, admin=token, read=reader, pid=pid)).encode()+b"\n")
            if len(sys.argv) == 4:
                from channel_operators import Operators
                operators = Operators(*sys.argv[2:], base, token, api, bins)
                operators.start()
            probe("baseline")
            bad = offer(2, (bins / "examples" / "unstable").read_bytes())
            event("available")
            versions = root / ".service-lasso" / "native-state" / "versions"
            check(not (versions / bad).exists())
            (root / "policy.json").write_text('{"automatic":true}')
            restored = event("rolled_back")
            check(restored["epoch"] >= 3 and restored["pid"] != first["pid"])
            check(request("/api/services")["services"][0]["lifecycle"]["pid"] == pid)
            probe("trial-refused")
            candidate = (bins / "examples" / "channel-candidate").read_bytes()
            check(candidate != binary)
            digest = offer(3, candidate)
            event("available")
            changed = event("activated")
            check(changed["epoch"] > restored["epoch"])
            check(request("/api/services")["services"][0]["lifecycle"]["pid"] == pid)
            probe("activated")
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
            probe("recovered")
            for expected in ["recovered", "rolled_back"]:
                os.kill(recovered["pid"], signal.SIGKILL)
                recovered = event(expected)
                probe("recovered-again" if expected == "recovered" else "rolled-back")
                check(request("/api/services")["services"][0]["lifecycle"]["pid"] == pid)
            check(Path(f"/proc/{recovered['pid']}/exe").resolve().name == hashlib.sha256(binary).hexdigest())
            check(request("/api/services")["services"][0]["lifecycle"]["pid"] == pid)
            check(not request("/api/services/demo/stop", True)["state"]["running"])
            deadline = time.monotonic() + 6
            while time.monotonic() < deadline and Path(f"/proc/{pid}").exists():
                time.sleep(.1)
            check(not Path(f"/proc/{pid}").exists())
            client.stdin.close()
            check(client.wait(timeout=10) == 0)
            check(len(receipts) == 6)
            print(json.dumps(dict(clientStages=receipts, ok=True)))
            print("PASS trial rollback, activation, changed-byte refusal and repeated-exit rollback with same managed service", pid)
        finally:
            try:
                proc.stdin.close()
                if client is not None and client.poll() is None:
                    client.kill()
                    client.wait(timeout=5)
                try:
                    check(proc.wait(timeout=10) == 0)
                except subprocess.TimeoutExpired:
                    proc.kill()
                    proc.wait(timeout=5)
                    raise
            finally:
                if operators is not None:
                    operators.close()
        if operators is not None:
            check(operators.initial == operators.identities())
            print(json.dumps(dict(stages=operators.observed, identities=operators.initial, host=host,
                                  retainedPane=True, cliReads=len(receipts), closed=True)))


if __name__ == "__main__":
    main()
