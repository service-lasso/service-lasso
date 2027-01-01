"""Stored command scheduling through a real native owner and process."""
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

if not __debug__ or len(sys.argv) != 3:
    raise SystemExit("assertions and current and previous binary directories required")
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


fixture = bin_dir / ("state-fixture.exe" if os.name == "nt" else "state-fixture")
subprocess.run([str(fixture), str(work), "create"], check=True, timeout=15)
program = tool("process-fixture")
pin = hashlib.sha256(Path(program).read_bytes()).hexdigest()
def cmd(*args):
    return dict(mode="command", permissions=["service.action.run"], nativeSubcommandsSha256=pin, requiresConfirmation=True,
                timeoutSeconds=20, args=list(args))

fast=dict(cron="*/2 * * * * *",enabled=True,parameters={"slot":7})
slow=dict(cron="*/5 * * * * *",enabled=True,parameters={"slot":7})
actions=dict(plain=dict(cmd("declared-schedule"), schedules=dict(fast=fast,slow=slow,off=dict(fast,enabled=False))),
             blocked=dict(cmd("declared-schedule"),permissions=["unknown"],schedules=dict(fast=fast)),
             manual=dict(cmd("declared-schedule"),manualOnly=True,schedules=dict(fast=fast)),
             drift=dict(cmd("declared-schedule"),nativeSubcommandsSha256="0"*64,schedules=dict(fast=fast)))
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


def stop():
    owner.stdin.close()
    code = owner.wait(timeout=20)
    assert code == 0


def request(path, key=None, data=None, status=200, token=admin):
    conn = http.client.HTTPConnection(api.hostname, api.port, timeout=24)
    try:
        headers = {"Authorization": "Bearer " + token, "Content-Type": "application/json"}
        if key:
            headers["Idempotency-Key"] = key
        conn.request("GET" if data is None else "POST", path,
                     json.dumps(data) if data is not None else None, headers)
        response = conn.getresponse()
        raw = response.read(262144).decode()
        assert all(x not in raw for x in (private, admin, observer, str(root), "PRIVATE_COMMAND"))
        assert response.status == status, (path, response.status, status, json.loads(raw).get("code"))
        return json.loads(raw)
    finally:
        conn.close()


def until(fn,timeout=10):
    end=time.monotonic()+timeout
    while time.monotonic()<end:
        if fn():
            return
        time.sleep(.04)
    raise AssertionError("deadline")

prefix="/api/native/v3/workflows/"
def submit(action,key,data=None,**kw):
    return request(prefix+"services/demo/actions/"+action+"/runs",key,body if data is None else data,**kw)
def view(run):
    return request(prefix+run)

passed=False
try:
    launch()
    state=work/".service-lasso/native-state"
    data=dict(confirm=True,scheduleId="fast",params={"slot":7})
    submit("plain","observer",status=403,token=observer)
    for name in ("blocked","manual","drift"):
        submit(name,"deny-"+name,data=data,status=409)
    for index,extra in enumerate((dict(confirm=False),dict(scheduleId="off"),dict(scheduleId="missing"),dict(params={"slot":8}),dict(workflowId="forged"),dict(payloadRef="x"))):
        submit("plain","invalid-"+str(index),data=dict(data,**extra),status=409)
    assert not list(state.rglob("declared-effects"))
    first=submit("plain","first",data=data,status=202)["runId"]
    assert submit("plain","again",data=data,status=202)["runId"]==first
    def effects():
        paths=list(state.rglob("declared-effects"))
        return [(name,int(at)) for name,at in (line.split() for line in paths[0].read_text().splitlines())] if paths else []
    ledger=state/"workflows/ledger.json"
    def snapshot(): return json.loads(ledger.read_bytes())
    def family(run): return [row for row in snapshot()["runs"] if row["origin"]==run]
    def stopped(run):
        rows=family(run)
        if any(row["status"]=="failed" for row in rows): raise AssertionError("scheduled effect failed")
        return rows and all(row["status"] in ("succeeded","cancelled") for row in rows)
    def account(run, schedule, step_ms):
        saved=snapshot(); rows=[row for row in saved["runs"] if row["origin"]==run]
        root=next(row for row in rows if row["id"]==run)
        floor=saved.get("retired",{}).get(run,root["due_at_ms"])
        retired,remainder=divmod(floor-root["due_at_ms"],step_ms)
        assert not remainder and retired>=0
        assert all(row["status"] in ("succeeded","cancelled") for row in rows)
        expected=set(range(retired+1))
        for row in rows:
            if row["id"] != run and row["tasks"][0]["status"]=="succeeded":
                index,extra=divmod(row["due_at_ms"]-root["due_at_ms"],step_ms)
                assert not extra and index not in expected
                expected.add(index)
        actual=[]
        for name,at in effects():
            if name==schedule:
                assert at>=root["due_at_ms"]
                index,extra=divmod(at-root["due_at_ms"],step_ms)
                assert not extra
                actual.append(index)
        assert len(actual)==len(set(actual)) and set(actual)==expected
    until(lambda:sum(name=="fast" for name,_ in effects())>=2,timeout=20)
    request(prefix+first+"/cancel",data=body,status=202)
    until(lambda:stopped(first),timeout=10)
    account(first,"fast",2000)
    slow_data=dict(confirm=True,scheduleId="slow",params={"slot":7})
    second=submit("plain","slow",data=slow_data,status=202)["runId"]
    assert submit("plain","slow-again",data=slow_data,status=202)["runId"]==second
    def settled(run,count):
        rows=family(run)
        if any(row["status"]=="failed" for row in rows): raise AssertionError("scheduled effect failed")
        return sum(name=="slow" for name,_ in effects())>=count and rows[-1]["status"]=="pending" and rows[-1]["due_at_ms"]>time.time()*1000+600
    until(lambda:settled(second,1),timeout=20)
    stop();owner=None
    before=effects()
    saved=ledger.read_bytes()
    prior=Path(sys.argv[2]).resolve(strict=True)
    suffix=".exe" if os.name=="nt" else ""
    prior_env={k:os.environ[k] for k in ("SystemRoot","TEMP","TMP") if k in os.environ}
    prior_env.update(PATH="",SERVICE_LASSO_API_TOKEN=admin,LASSO_OBSERVER_TOKEN=observer)
    check=subprocess.run([prior/("lasso-gateway"+suffix),work,catalog,prior/("lasso-process-custodian"+suffix),prior/("lasso-api"+suffix)],env=prior_env,cwd=root,input=b"",capture_output=True,timeout=20)
    assert check.returncode and b'"ready"' not in check.stdout and ledger.read_bytes()==saved and effects()==before
    launch()
    assert submit("plain","after",data=slow_data,status=202)["runId"]==second
    until(lambda:settled(second,sum(name=="slow" for name,_ in before)+1),timeout=20)
    request(prefix+second+"/cancel",data=body,status=202)
    until(lambda:stopped(second),timeout=10)
    account(second,"slow",5000)
    cancelled_due=max(row["due_at_ms"] for row in family(second) if row["status"]=="cancelled")
    stop();owner=None
    final=effects()
    launch()
    assert view(first)["runId"]==first and view(second)["runId"]==second
    until(lambda:time.time()*1000>cancelled_due+500,timeout=10)
    assert stopped(first) and stopped(second)
    assert effects()==final
    stop();owner=None
    assert effects()==final
    passed=True
    print(json.dumps(dict(ok=True,recurrence=True,replay=True,priorRefused=True,restart=True,cancelled=True,observerDenied=True)))
finally:
    if owner and owner.poll() is None: stop()
    if passed: shutil.rmtree(root)
    else: print("Retained generated fixture",root,file=sys.stderr)
