"""Real sessions, isolated scheduled dispatch and revocation."""
import socket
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

if not __debug__ or len(sys.argv)!=2:
    raise SystemExit("assertions and a trusted binary directory required")
os.umask(0o077)
root = Path(tempfile.mkdtemp(prefix="native-command-")).resolve()
work = root / "workspace"
work.mkdir(mode=0o700)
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
with socket.socket() as sock:
    sock.bind(("127.0.0.1",0))
    port = sock.getsockname()[1]
def listening():
    try:
        with socket.create_connection(("127.0.0.1",port),timeout=.25) as c:
            return c.recv(100).strip() == b"owned-health"
    except OSError:
        return False

def cmd(*args):
    return dict(mode="command", permissions=["service.action.run"], nativeSubcommandsSha256=pin, requiresConfirmation=True,
                timeoutSeconds=20, args=list(args))

def chain(first):
    return dict(mode="workflow",permissions=["service.action.run"],steps=[dict(id="one",actionId=first),dict(id="two",actionId="next")])

actions=dict(first=cmd("task-first"),next=cmd("task-next"),hold=cmd("workflow-tree",str(port)),
             serial=chain("first"),abort=chain("hold"))
actions["abort"]["schedules"]=dict(minute=dict(cron="* * * * *",enabled=True), future=dict(cron="0 0 29 2 *",enabled=True),off=dict(cron="* * * * *",enabled=False))
due=time.gmtime(time.time()+9)
future=dict(cron=f"{due.tm_sec} {due.tm_min} {due.tm_hour} * * *",enabled=True)
actions["serial"]["schedules"]=dict(later=future)
actions["start"]=dict(mode="built-in",nativeAction="start",schedules=dict(later=future))
actions["stop"]=dict(mode="built-in",nativeAction="stop")
manifest=dict(id="demo",name="Demo",executable=program,actions=actions)
file=folder/"service.json"
file.write_text(json.dumps(manifest))
body=dict(confirm=True)
def launch():
    global owner, api
    env = {k: os.environ[k] for k in ("SystemRoot", "TEMP", "TMP") if k in os.environ}
    env.update(PATH="", SERVICE_LASSO_API_TOKEN=admin, LASSO_OBSERVER_TOKEN=observer)
    owner = subprocess.Popen([tool("gateway"), work, catalog, tool("process-custodian"), tool("api")],
                             env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE, cwd=root)
    ready = queue.Queue()
    threading.Thread(target=lambda: ready.put(owner.stdout.readline(8192)), daemon=True).start()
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
        headers = {"Content-Type":"application/json"}
        if token:
            headers["Authorization"]="Bearer "+token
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


def until(fn,timeout=12):
    end=time.monotonic()+timeout
    while time.monotonic()<end:
        if fn():
            return
        time.sleep(.04)
    raise AssertionError("deadline")

prefix="/api/native/v3/workflows/"
def login():
    result=request("/api/runtime/auth/local",data=dict(method="token",token=admin),token=None)
    return result["session"]["token"]

def revoke(token):
    request("/api/runtime/auth/logout",data={},token=token)

passed=False
try:
    launch()
    one,two=login(),login()
    state=work/".service-lasso/native-state"
    ledger=state/"workflows/ledger.json"
    def current(run):
        return next(r for r in json.loads(ledger.read_bytes())["runs"] if r["id"]==run)
    route="/api/services/demo/actions/"
    native=prefix+"services/demo/actions/"
    stop_run=request(route+"stop/runs","first",body,token=one)["run"]["runId"]
    until(lambda:current(stop_run)["status"]=="succeeded")
    assert request(route+"stop/runs",token=one)["runs"][0]["runId"]==stop_run
    for peer in (two,admin):
        assert request(route+"stop/runs",token=peer)["runs"]==[]
        request("/api/workflows/runs/"+stop_run+"/cancel",data=body,status=404,token=peer)
    held=request(native+"abort/runs","held",body,status=202,token=one)["runId"]
    until(listening)
    assert request(prefix+held,token=one)["runId"]==held
    for peer in (two,admin):
        request(prefix+held,token=peer,status=404)
        request(prefix+held+"/cancel",data=body,status=404,token=peer)
    revoke(one)
    request(prefix+held,token=one,status=401)
    until(lambda:not listening() and current(held)["status"] in ("failed","cancelled"))
    assert not list(state.rglob("effects"))
    legacy=dict(confirm=True,scheduleId="later",source="scheduler",workflowId="demo.start.later")
    later=request(route+"start/runs","later",legacy,token=two)["run"]["runId"]
    third=login()
    serial=request(native+"serial/runs","next",dict(body,scheduleId="later"),status=202,token=third)["runId"]
    assert current(later)["status"]==current(serial)["status"]=="pending"
    revoke(two)
    stop()
    launch()
    peer=login()
    assert request(route+"start/runs",token=peer)["runs"]==[]
    request(prefix+serial,token=peer,status=404)
    until(lambda:all(current(r)["status"]=="failed" for r in (later,serial)),timeout=18)
    assert not list(state.rglob("effects")) and not list(state.rglob("first"))
    assert current(later)["error"]=="workflow_authority_changed"
    assert current(serial)["error"]=="authority_revoked"
    assert not request("/api/services")["services"][0]["lifecycle"]["running"]
    stop()
    assert all(token.encode() not in ledger.read_bytes() for token in (admin,one,two,third,peer))
    passed=True
    print(json.dumps(dict(ok=True,peerDenied=True,activeDrained=True,logout=True,restart=True,
                          revokedBuiltin=True,revokedCooperative=True)))
finally:
    if owner and owner.poll() is None:
        stop()
    if passed:
        shutil.rmtree(root)
    else:
        print("Retained failed fixture",root)
