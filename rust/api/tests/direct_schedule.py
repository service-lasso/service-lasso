"""Direct payload-free scheduling through a real native owner and process."""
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

if not __debug__ or len(sys.argv)!=3:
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

fast=dict(cron="*/2 * * * * *",enabled=True,parameters={"slot":7})
optional=dict(required=False,schema=dict(type="object",properties=dict(input=dict(type="string")),additionalProperties=False))
base=dict(cmd("recurring-receipt"),payload=optional,schedules=dict(fast=fast,off=dict(fast,enabled=False)))
actions=dict(plain=base,handler=dict(base,mode="handler",args=["exit"],
             commandline={"default":json.dumps(program,ensure_ascii=False)+" recurring-receipt"}),
             blocked=dict(base,permissions=["unbound"]),manual=dict(base,manualOnly=True),
             needs=dict(base,payload=dict(required=True,references=True)),
             drift=dict(base,nativeSubcommandsSha256="0"*64))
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
def route(name):
    return prefix+"services/demo/actions/"+name+"/runs"
def view(run):
    return request(prefix+run)
passed=False
try:
    launch()
    state=work/".service-lasso/native-state"
    data=dict(confirm=True,scheduleId="fast",params={"slot":7})
    request(route("plain"),"observer",data,status=403,token=observer)
    for name in ("blocked","manual","needs","drift"):
        request(route(name),"reject-"+name,data,status=409)
    for i,extra in enumerate([dict(confirm=False),dict(source="scheduler"),dict(scheduleId="off"),
            dict(scheduleId="missing"),dict(params={"slot":8}),dict(payloadRef=None),
            dict(payload={"input":private}),dict(workflowId="forged")]):
        request(route("plain"),"deny-"+str(i),dict(data,**extra),status=409)
    request(route("plain"),"absent",body,status=409)
    assert not list(state.rglob("recurring"))
    ledger=state/"workflows/ledger.json"
    def rows():
        return json.loads(ledger.read_bytes())["runs"]
    def effects():
        paths=list(state.rglob("recurring"))
        return paths[0].read_text().splitlines() if paths else []
    def settled(name,total):
        active=[r for r in rows() if r["action_id"]==name]
        assert not any(r["status"]=="failed" for r in active), [r["error"] for r in active]
        return (effects().count(name)>=total and active[-1]["status"]=="pending"
                and active[-1]["due_at_ms"]>time.time()*1000+600)
    prior=Path(sys.argv[2]).resolve(strict=True)
    for name in ("plain","handler"):
        run=request(route(name),name,data,status=202)["runId"]
        assert request(route(name),"again-"+name,data,status=202)["runId"]==run
        until(lambda:settled(name,1))
        stop()
        raw=ledger.read_bytes()
        old=effects()
        check=subprocess.run([prior/"lasso-gateway",work,catalog,prior/"lasso-process-custodian",prior/"lasso-api"],
                   env=dict(PATH="",SERVICE_LASSO_API_TOKEN=admin,LASSO_OBSERVER_TOKEN=observer),cwd=root,input=b"",capture_output=True,timeout=20)
        assert check.returncode and b'"ready"' not in check.stdout
        assert ledger.read_bytes()==raw and effects()==old
        launch()
        assert request(route(name),"after-"+name,data,status=202)["runId"]==run
        until(lambda:settled(name,old.count(name)+3), timeout=20)
        request(prefix+run+"/cancel",data=body,status=202)
        assert all(r["status"] in ("succeeded","cancelled") for r in rows())
        # The owner compacts successful successors. Verify contiguous UTC slots,
        # the sealed boundary and the retained tail against actual child writes.
        snapshot=json.loads(ledger.read_bytes())
        family=[r for r in snapshot["runs"] if r["origin"]==run]
        assert family[0]["id"]==run and family[0]["status"]=="succeeded"
        assert family[0]["schedule"]=={"Cron":{"expression":fast["cron"],"timezone":"UTC"}}
        floor=snapshot["retired"][run]
        assert len(snapshot["commitments"][run])==64
        retired,remainder=divmod(floor-family[0]["due_at_ms"],2000)
        assert not remainder and retired>=1
        assert family[-1]["status"]=="cancelled"
        for index,row in enumerate(family[1:],1):
            assert row["action_id"]==name and row["due_at_ms"]==floor+2000*index
        assert all(r["status"]=="succeeded" for r in family[:-1])
        assert effects().count(name)==retired+len(family)-1
    stop()
    final=effects()
    launch()
    time.sleep(2.4)
    assert effects()==final
    stop()
    passed=True
    print(json.dumps(dict(ok=True,actions=final,priorRefused=True,recurrence=True,permissionDenied=True,
                          restart=True,cancelled=True,manualRefused=True,referenceRequired=True)))
finally:
    if owner and owner.poll() is None:
        stop()
    if passed:
        shutil.rmtree(root)
    else:
        print("Retained failed fixture",root)
