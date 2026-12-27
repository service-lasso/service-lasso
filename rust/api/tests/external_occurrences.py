"""Authenticated native commands with a private generated catalog and empty PATH."""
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
schedule = dict(enabled=True,cron="* * * * * *",parameters={"slot":7})
base=dict(mode="command",permissions=["service.action.run"],nativeSubcommandsSha256=pin,
          requiresConfirmation=True,args=["external-receipt"],timeoutSeconds=12,
          schedules=dict(minute=schedule,off=dict(schedule,enabled=False)))
handler=dict(base,mode="handler",args=["exit"],
             commandline={"default":json.dumps(program,ensure_ascii=False)+" external-receipt"},
             payload=dict(required=True,references=True,schema=dict(type="object",required=["input"],
                          properties=dict(input=dict(type="string")),additionalProperties=False)))
actions=dict(dispatch=base,external=handler,restricted=dict(base,manualOnly=True),
             denied=dict(base,permissions=["arbitrary"]),drift=dict(base,nativeSubcommandsSha256="0"*64))
manifest=dict(id="demo",name="Demo",executable=program,actions=actions)
(folder/"service.json").write_text(json.dumps(manifest))
body=dict(source="dagu",confirm=True,params={"slot":7},workflowId="external.workflow",scheduleId="minute")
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


passed=False
try:
    env = {k: os.environ[k] for k in ("SystemRoot", "TEMP", "TMP") if k in os.environ}
    subprocess.run([bin_dir / ("state-fixture.exe" if os.name == "nt" else "state-fixture"), work, "create"],
                   env=dict(env, PATH=""),check=True,timeout=10)
    launch()
    state=work/".service-lasso/native-state"
    post("dispatch","observer",token=observer,status=403)
    for key,extra in enumerate([dict(confirm=False),dict(source="manual"),dict(source="other"),dict(workflowId=None),
            dict(workflowId="../other"),dict(scheduleId="off"),dict(scheduleId="absent"),
            dict(actor="forged"),dict(parentActionId="external"),dict(stepId="extra"),
            dict(params={"slot":8}),dict(payload={"input":private}),dict(payloadRef="../bad")]):
        post("dispatch","reject-"+str(key),dict(body,**extra),status=409)
    for name in ["restricted","denied","drift","external"]:
        post(name,"blocked-"+name,status=409)
    assert not list(state.rglob("deliveries"))
    accepted=[]
    for name in ("dispatch","external"):
        for source in ("dagu","scheduler"):
            data=dict(body,source=source)
            if name=="external":
                data.update(payloadRef="request")
            key=name+"-"+source
            result=post(name,key,data)
            observed=result["run"]
            assert result["ok"] and observed["exitCode"]==0
            assert observed["metadata"]["params"]=={}
            for field in ("source","workflowId","scheduleId"):
                assert observed["metadata"][field]==data[field]
            assert post(name,key,data)==result
            post(name,key,dict(data,workflowId="different"),status=409)
            post(name,key,dict(data,source="scheduler" if source=="dagu" else "dagu"),status=409)
            accepted.append((name,key,data,result))
        if name=="dispatch":
            directory,=(state/"services/run/demo").glob("*/data")
            payload=directory.parent/".state/action-payloads"
            payload.mkdir(parents=True,mode=0o700,exist_ok=True)
            ref=payload/"request.json"
            ref.write_text(json.dumps({"input":private}))
    expected=["dagu|","scheduler|","dagu|request","scheduler|request"]
    receipts=directory/"deliveries"
    assert receipts.read_text().splitlines()==expected
    stop()
    assert private.encode() not in (state/"state.json").read_bytes()
    launch()
    for name,key,data,result in accepted:
        assert post(name,key,data)==result
    ref.write_text(json.dumps({"input":secrets.token_hex(24)}))
    post(name,key,data,status=409)
    time.sleep(2.2)
    stop()
    assert receipts.read_text().splitlines()==expected
    ledger=state/"workflows/ledger.json"
    assert not ledger.exists() or not json.loads(ledger.read_bytes())["runs"]
    passed=True
    print(json.dumps(dict(ok=True,externalOccurrences=4,replay=True,restart=True,
                          sourceBound=True,stalePayloadDenied=True,recurrence=False)))
finally:
    if owner and owner.poll() is None:
        stop()
    if passed:
        shutil.rmtree(root)
    else:
        print("Retained failed fixture",root)
