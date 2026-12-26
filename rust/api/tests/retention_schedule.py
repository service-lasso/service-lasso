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

interrupt=sys.argv[3:]==["--interrupt"]
if not __debug__ or (len(sys.argv) != 3 and not interrupt):
    raise SystemExit("assertions and current and previous binary directories required")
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
def cmd(*args):
    return dict(mode="command", permissions=["service.action.run"], nativeSubcommandsSha256=pin, requiresConfirmation=True,
                timeoutSeconds=20, args=list(args))

def chain(first):
    return dict(mode="workflow",permissions=["service.action.run"],steps=[dict(id="one",actionId=first),dict(id="two",actionId="next")])

actions=dict(first=cmd("task-first"),next=cmd("task-next"),serial=chain("first"))
due=time.gmtime(time.time()+80)
actions["stored"]={**cmd("stored-task"),"payload":{"required":True,"references":True,"schema":{"type":"object","properties":{"input":{"type":"string"}},"required":["input"],"additionalProperties":False}},"schedules":{"minute":dict(cron="*/5 * * * * *" if interrupt else "* * * * * *",enabled=True),"later":dict(cron=f"{due.tm_min} {due.tm_hour} * * *",enabled=True)}}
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
def submit(action,key,**kw):
    return request(prefix+"services/demo/actions/"+action+"/runs",key,body,**kw)
def view(run):
    return request(prefix+run)

passed=False
try:
    launch()
    first=submit("serial","bootstrap",status=202)["runId"]
    until(lambda:view(first)["status"]=="succeeded")
    state=work/".service-lasso/native-state"
    run,=(state/"services/run/demo").glob("*/data")
    folder=run.parent/".state/action-payloads"
    folder.mkdir(mode=0o700,parents=True,exist_ok=True)
    path=folder/"request.json"
    effect=run/"stored-effect"
    route=prefix+"services/demo/actions/stored/runs"
    data=dict(confirm=True,scheduleId="minute",payloadRef="request")
    request(route,"missing",data,status=409)
    request(route,"escape",dict(data,payloadRef="../request"),status=409)
    path.write_text('{"input":false}')
    request(route,"schema",data,status=409)
    path.write_text(json.dumps({"input":private}))
    request(route,"denied",data,status=403,token=observer)
    request(route,"spoof",dict(data,source="scheduler"),status=409)
    request(route,"inline",dict(data,payload={"input":private}),status=409)
    request(prefix+"services/demo/actions/serial/runs","nested",data,status=409)
    assert not effect.exists()
    active=request(route,"one",data,status=202)["runId"]
    until(lambda:view(active)["status"] in ("succeeded","failed"))
    assert view(active)["status"]=="succeeded",view(active)
    ledger=state/"workflows/ledger.json"
    stale=ledger.read_bytes()
    def effects():
        return len(effect.read_bytes())
    def settled(count):
        doc=json.loads(ledger.read_bytes())
        latest=doc["runs"][-1]
        assert not any(r["status"]=="failed" for r in doc["runs"])
        return effects()>=count and latest["status"]=="pending" and latest["due_at_ms"]>time.time()*1000+350
    if interrupt:
        # Capture the actual successful, unretired prefix, including the
        # next pending slot. Keep the later sealed native command commit.
        def capture():
            global before
            before=ledger.read_bytes()
            rows=json.loads(before)["runs"]
            return len(rows)==4 and rows[-2]["status"]=="succeeded" and rows[-1]["status"]=="pending" and rows[-1]["due_at_ms"]>time.time()*1000+2500
        until(capture,timeout=18)
        until(lambda:len(json.loads(ledger.read_bytes())["runs"])==3,timeout=3)
    else:
        until(lambda:settled(5),timeout=18)
    stop()
    def verify():
        raw=ledger.read_bytes()
        doc=json.loads(raw)
        assert doc["version"]==4 and doc["commitments"] and len(doc["runs"])<=6
        assert private.encode() not in raw and private.encode() not in (state/"state.json").read_bytes()
        return raw
    good=verify()
    n=effects()
    statefile=state/"state.json"
    saved=statefile.read_bytes()
    def inspect(ok):
        files=[statefile,state/"accepted.json",ledger]
        def image():
            return [p.read_bytes() if p.exists() else None for p in files]
        before=image()
        check=subprocess.run([tool("gateway"),"--inspect-journals",work],env=dict(PATH=""),
                             cwd=root,input=b"",capture_output=True,timeout=10)
        assert before==image() and effects()==n
        assert private.encode() not in check.stdout+check.stderr
        if ok:
            assert check.returncode==0 and not check.stderr,check.stderr
            assert json.loads(check.stdout)==dict(generation=json.loads(before[0])["generation"],
                scope="operator-workflow-command-v2",selectionAuthorized=False)
        else:
            assert check.returncode==1 and not check.stdout
            assert b"linked command journal refused" in check.stderr,check.stderr
    inspect(False)  # pending recurrence
    prior=Path(sys.argv[2]).resolve(strict=True)
    running=json.loads(stale)
    slot=running["runs"][-1]
    slot["status"]="running"
    slot["tasks"][0].update(status="running",attempts=1)
    for image,raw in [(bin_dir,stale),(bin_dir,json.dumps(running).encode()),(prior,good)]:
        ledger.write_bytes(raw)
        check=subprocess.run([image/"lasso-gateway",work,catalog,image/"lasso-process-custodian",image/"lasso-api"],env=dict(PATH="",SERVICE_LASSO_API_TOKEN=admin,LASSO_OBSERVER_TOKEN=observer),cwd=root,input=b"",capture_output=True,timeout=20)
        assert check.returncode and b'"ready"' not in check.stdout and effects()==n
        assert ledger.read_bytes()==raw and statefile.read_bytes()==saved
        if image==bin_dir:
            assert b"coverage mismatch" in check.stderr,check.stderr
    ledger.write_bytes(before if interrupt else good)
    launch()
    assert request(route,"again",data,status=202)["runId"]==active
    if interrupt:
        # Leave the real command floor advanced, restore only the immediate
        # pre-replacement workflow bytes and retry the exact retirement.
        # No old reader or negative startup may have changed either file.
        until(lambda:ledger.read_bytes()==good,timeout=3)
        assert effects()==n
    else:
        until(lambda:settled(132),timeout=180)
    request(prefix+active+"/cancel",data=body,status=202)
    stop()
    verify()
    n=effects()
    inspect(True)
    retired=ledger.with_name("saved-by-test")
    ledger.rename(retired)
    try:
        inspect(False)  # no workflow ledger for the existing sealed command floor
    finally:
        retired.rename(ledger)
    accepted=state/"accepted.json"
    original=statefile.read_bytes()
    original_accepted=accepted.read_bytes()
    try:
        doc=json.loads(original)
        commands=doc["documents"]["command-runs-v1"]
        commands["coverage"]["epoch"]="0"*64
        bad=json.dumps(doc,separators=(",",":")).encode()
        for f in (statefile,accepted):
            f.write_bytes(bad)
        inspect(False)  # command seal no longer matches
    finally:
        statefile.write_bytes(original)
        accepted.write_bytes(original_accepted)
    inspect(True)
    launch()
    time.sleep(5.2 if interrupt else 2.1)
    assert effects()==n and effect.read_bytes()==b"x"*n
    stop()
    passed=True
    print(json.dumps(dict(ok=True,offlineCoverage=True,interruptedRetirement=interrupt,effects=n,staleRefused=True,restart=True,cancelled=True)))
finally:
    if owner and owner.poll() is None:
        stop()
    if passed:
        shutil.rmtree(root)
    else:
        print("Retained failed fixture",root)
