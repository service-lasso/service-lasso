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

def chain(first):
    return dict(mode="workflow",permissions=["service.action.run"],steps=[dict(id="one",actionId=first),dict(id="two",actionId="next")])

actions=dict(first=cmd("task-first"),next=cmd("task-next"),serial=chain("first"))
due=time.gmtime(time.time()+80)
actions["stored"]={**cmd("stored-task"),"payload":{"required":True,"references":True,"schema":{"type":"object","properties":{"input":{"type":"string"}},"required":["input"],"additionalProperties":False}},"schedules":{"minute":dict(cron="* * * * *",enabled=True),"later":dict(cron=f"{due.tm_min} {due.tm_hour} * * *",enabled=True)}}
manifest=dict(id="demo",name="Demo",executable=program,actions=actions)
file=folder/"service.json"
case = sys.argv[2]
permissions = {"empty": [], "explicit": ["service.action.run"],
               "mixed": ["service.action.run", "unknown"], "unknown": ["unknown"],
               "duplicate": ["service.action.run", "service.action.run"], "malformed": "service.action.run"}
if case == "omitted": del actions["serial"]["permissions"]
elif case in permissions: actions["serial"]["permissions"] = permissions[case]
else: raise ValueError("case")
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
    state=work/".service-lasso/native-state"
    submit("serial","observer",status=403,token=observer)
    assert not list(state.rglob("effects"))
    allowed=case in ("omitted","empty","explicit")
    answer=submit("serial","same-key",status=202 if allowed else 409)
    if allowed:
        first=answer["runId"]
        until(lambda:view(first)["status"]=="succeeded")
        assert submit("serial","same-key",status=202)["runId"]==first
        assert [p.read_bytes() for p in state.rglob("effects")]==[b"x"]
        stop(); owner=None
        launch()
        assert submit("serial","same-key",status=202)["runId"]==first
        assert [p.read_bytes() for p in state.rglob("effects")]==[b"x"]
    else:
        assert answer["code"]=="unsupported_action"
        assert not list(state.rglob("effects"))
    stop(); owner=None
    passed=True
    print(json.dumps(dict(ok=True,case=case,allowed=allowed,observerDenied=True,replayAndRestart=allowed)))
finally:
    if owner and owner.poll() is None: stop()
    if passed: shutil.rmtree(root)
    else: print("Retained generated fixture",root,file=sys.stderr)
