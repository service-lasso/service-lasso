"""Authenticated native commands with a private generated catalog and empty PATH."""
import concurrent.futures
import hashlib
import http.client
import json
import os
from pathlib import Path
import queue
import secrets
import shutil
import subprocess
import sys
import tempfile
import threading
import time
from urllib.parse import urlsplit

if not __debug__ or (len(sys.argv) != 2 and sys.argv[2:]!=["--platform-actions"]):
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


def tool(name):
    return str(bin_dir / ("lasso-" + name + (".exe" if os.name == "nt" else "")))


program = tool("process-fixture")
pin = hashlib.sha256(Path(program).read_bytes()).hexdigest()
policy = dict(inline=True, references=True, allowMixed=True, recordInlineFields=["slot"])
base = dict(mode="command", nativeSubcommandsSha256=pin, requiresConfirmation=True,
            timeoutSeconds=15, args=["command-receipt"], payload=policy)
actions = dict(capture=base, hold=dict(base, args=["command-receipt", "wait"]),
               timeout=dict(base, args=["sleep"], timeoutSeconds=1),
               fail=dict(base, args=["exit"]), denied=dict(base, permissions=["materialize"]),
               revoked=dict(base, nativeSubcommandsSha256="0"*64))
if sys.argv[2:]==["--platform-actions"]:
    platform={"win32":"win32","darwin":"darwin"}.get(sys.platform,"linux")
    quoted=json.dumps(program,ensure_ascii=False)
    line=quoted+" command-receipt"
    actions.update(
        capture=dict(base,mode="handler",args=["exit"],commandline={platform:line,"default":"other exit"}),
        hold=dict(base,mode="handler",args=["exit"],commandline={"default":line+" wait"}),
        bare=dict(base,mode="handler"),
        mismatch=dict(base,mode="handler",commandline={"default":"wrong command-receipt"}),
        disabled=dict(base,mode="handler",commandline={platform:"","default":line}),
        syntax=dict(base,commandline={"default":quoted+" 'broken"}),
        unsafe=dict(base,commandline={"default":line+" ../file"}),
        missing=dict(base,commandline={"default":"  "}),
        interpreter=dict(base,commandline={"default":"sh execute"}),
        dynamic=dict(base,commandline={"default":line+" ${INPUT}"}),
        revoked=dict(base,mode="handler",commandline={"default":line},nativeSubcommandsSha256="0"*64),
        denied=dict(base,mode="handler",commandline={"default":line},permissions=["materialize"]))
manifest = dict(id="demo", name="Demo", executable=program, actions=actions)
file = folder / "service.json"
file.write_text(json.dumps(manifest))
for i in range(5):
    peer = "peer" + str(i)
    (catalog / peer).mkdir()
    (catalog / peer / "service.json").write_text(json.dumps(dict(manifest, id=peer)))
body = dict(confirm=True, params={"slot": 1}, payload={"slot": 2, "private": private})


def launch(*, supervised=False, previous=None):
    global owner, api
    env = {k: os.environ[k] for k in ("SystemRoot", "TEMP", "TMP") if k in os.environ}
    env.update(PATH="", SERVICE_LASSO_API_TOKEN=admin, LASSO_OBSERVER_TOKEN=observer)
    if supervised:
        env["LASSO_SUPERVISED_HTTP"] = "resume-v1" if previous else "start-v1"
    owner = subprocess.Popen([tool("gateway"), work, catalog, tool("process-custodian"), tool("api")],
                             env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE, cwd=root)
    if supervised:
        key = secrets.token_bytes(32)
        owner.stdin.write(key + (previous or b""))
        owner.stdin.flush()
    ready = queue.Queue()
    threading.Thread(target=lambda: ready.put(owner.stdout.readline(8192)), daemon=True).start()
    event = json.loads(ready.get(timeout=15))
    assert event["event"] == "ready"
    api = urlsplit(event["api"])
    if supervised:
        return key


def stop(crash=False, uncertain=False):
    if crash:
        owner.kill()
    owner.stdin.close()
    code = owner.wait(timeout=20)
    assert (code != 0) == (crash or uncertain)


def request(path, key=None, data=None, status=200, token=admin, drop=False):
    conn = http.client.HTTPConnection(api.hostname, api.port, timeout=24)
    try:
        headers = {"Authorization": "Bearer " + token, "Content-Type": "application/json"}
        if key:
            headers["Idempotency-Key"] = key
        conn.request("GET" if data is None else "POST", path,
                     json.dumps(data) if data is not None else None, headers)
        if drop:
            return conn
        response = conn.getresponse()
        raw = response.read(262144).decode()
        assert all(x not in raw for x in (private, admin, observer, str(root), "PRIVATE_COMMAND"))
        assert response.status == status, (path, response.status, status, json.loads(raw).get("code"))
        return json.loads(raw)
    finally:
        if not drop:
            conn.close()


def post(action, key, data=body, **kwargs):
    return request("/api/services/demo/actions/" + action + "/runs", key, data, **kwargs)


def until(fn):
    end = time.monotonic() + 10
    while time.monotonic() < end:
        if fn():
            return
        time.sleep(.03)
    raise AssertionError("deadline")


lookup = "/api/native/command-runs/by-key"
try:
    env = {k: os.environ[k] for k in ("SystemRoot", "TEMP", "TMP") if k in os.environ}
    subprocess.run([bin_dir / ("state-fixture.exe" if os.name == "nt" else "state-fixture"), work, "create"], env=dict(env, PATH=""), check=True,
                   timeout=10, stdout=subprocess.DEVNULL)
    launch()
    if "bare" in actions:
        for name in ["bare","mismatch","disabled","syntax","unsafe","missing","interpreter","dynamic"]:
            post(name,"negative-"+name,status=409)
    post("capture", "unauth", token=observer, status=403)
    for action, data in [("denied", body), ("revoked", body), ("capture", dict(body, confirm=False)),
                         ("capture", dict(body, source="scheduler")), ("capture", dict(body, payloadRef="../bad"))]:
        post(action, "reject", data, status=409)
    post("capture", None, status=409)
    result = post("capture", "accepted")
    assert result["ok"] and result["run"]["exitCode"] == 0
    assert result["run"]["metadata"]["params"] == {}
    assert post("capture", "accepted") == result
    post("capture", "accepted", dict(body, params={"slot": 8}), status=409)
    directory, = (work / ".service-lasso/native-state/services/run/demo").glob("*/data")
    effects = directory / "effects"
    assert effects.read_bytes() == b"effect\n"
    refs = directory.parent / ".state/action-payloads"
    refs.mkdir()
    (refs / "sample.json").write_text('{"slot":0,"base":true}')
    assert post("capture", "mixed", dict(body, payloadRef="sample"))["run"]["metadata"]["payload"]["source"] == "mixed"
    assert post("fail", "failure")["run"]["exitCode"] == 7
    assert post("timeout", "timeout")["run"]["status"] == "timeout"
    with concurrent.futures.ThreadPoolExecutor(max_workers=2) as pool:
        waiting = pool.submit(post, "hold", "cancel")
        until(lambda: effects.read_bytes().count(b"effect") == 3)
        active = request(lookup, "cancel")
        assert active["state"] == "claimed" and not waiting.done()
        post("capture", "other", status=409)
        request(lookup, "cancel", token=observer, status=403)
        request(lookup + "/cancel", "cancel", {"confirm": True}, status=202)
        cancelled = waiting.result(timeout=10)
        assert cancelled["run"]["nativeCompletion"] == "cancelled" and not cancelled["ok"]
    # Fill the global limit with different services. The fifth service cannot
    # produce data or receive a claim until a slot is released.
    with concurrent.futures.ThreadPoolExecutor(max_workers=4) as pool:
        jobs = []
        for i in range(4):
            key = "peer" + str(i)
            jobs.append(pool.submit(request, "/api/services/" + key + "/actions/hold/runs", key, body))
            until(lambda: any((directory.parents[2] / key).glob("*/data/effects")))
        request("/api/services/peer4/actions/hold/runs", "peer4", body, status=409)
        assert not (directory.parents[2] / "peer4").exists()
        for i in range(4):
            request(lookup + "/cancel", "peer" + str(i), {"confirm": True}, status=202)
        assert all(job.result(timeout=10)["run"]["nativeCompletion"] == "cancelled" for job in jobs)
    # Revoke the live declaration. Stale preparation may not launch.
    original = file.read_bytes()
    file.write_text(json.dumps(dict(manifest, name="Changed")))
    post("capture", "drift", status=409)
    file.write_bytes(original)
    assert effects.read_bytes().count(b"effect") == 3
    stop()
    key = launch(supervised=True)
    assert post("capture", "accepted") == result
    dropped = post("hold", "interrupted", drop=True)
    until(lambda: effects.read_bytes().count(b"effect") == 4)
    dropped.close()
    assert request(lookup, "interrupted")["state"] == "claimed"
    stop(crash=True)
    launch(supervised=True, previous=key)
    assert request(lookup, "interrupted")["state"] == "uncertain"
    post("hold", "interrupted", status=503)
    assert effects.read_bytes() == b"effect\n"*4
    with concurrent.futures.ThreadPoolExecutor(max_workers=3) as pool:
        jobs = []
        for i in range(3):
            peer = "peer" + str(i)
            jobs.append(pool.submit(request, "/api/services/" + peer + "/actions/hold/runs",
                                    "retry-" + peer, body))
            until(lambda: any(f.read_bytes().count(b"effect") == 2 for f in (directory.parents[2] / peer).glob("*/data/effects")))
        request("/api/services/peer4/actions/hold/runs", "capacity", body, status=409)
        assert not (directory.parents[2] / "peer4").exists()
        for i in range(3):
            request(lookup + "/cancel", "retry-peer" + str(i), {"confirm": True}, status=202)
        assert all(job.result(timeout=10)["run"]["nativeCompletion"] == "cancelled" for job in jobs)
    stop(uncertain=True)
    shutil.rmtree(root)
    print(json.dumps(dict(ok=True, demoEffects=4, uncertainReserved=True, cancellation=True, ownerLoss=True, replay=True)))
except BaseException:
    if owner is not None and owner.poll() is None:
        owner.stdin.close()
        try:
            owner.wait(timeout=20)
        except subprocess.TimeoutExpired:
            owner.kill()
            owner.wait(timeout=5)
    print("Retained generated command fixture", root, file=sys.stderr)
    raise
