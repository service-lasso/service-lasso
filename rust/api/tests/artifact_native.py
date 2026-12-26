"""Actual native components retain optional artifact lifetime across parent loss."""
import hashlib
import http.client
import json
import os
from pathlib import Path
import queue
import secrets
import select
import shutil
import signal
import subprocess
import sys
import tempfile
import threading
import time
from urllib.parse import urlsplit
if not __debug__ or len(sys.argv) not in (3,4):raise SystemExit('assertions, binaries, guard fixture and optional --required needed')
binary,fixture=map(lambda p:Path(p).resolve(strict=True),sys.argv[1:3]);required=sys.argv[3:]==['--required']
root=Path(tempfile.mkdtemp(prefix='native-artifact-members-',dir=Path.home()));root.chmod(0o700);owner=None;worker_fd=None;custodian_fd=None;passed=False
mini={k:v for k,v in os.environ.items() if k in ['SystemRoot','SYSTEMROOT','TEMP','TMP']};mini['PATH']=''
admin,observer=secrets.token_hex(32),secrets.token_hex(32)
folder=root/'control';folder.mkdir(mode=0o700);profile=folder/'profile.json';subprocess.run([fixture,'create',folder,profile],env=mini,check=True,stdout=subprocess.DEVNULL)
tag=hashlib.sha256(profile.read_bytes()).hexdigest();catalog=root/'catalog';catalog.mkdir(mode=0o700);work=root/'workspace';work.mkdir(mode=0o700)

def tool(name):return binary/('lasso-'+name+('.exe' if os.name=='nt' else ''))
def env(with_profile=True):
 value=dict(mini,SERVICE_LASSO_API_TOKEN=admin,LASSO_OBSERVER_TOKEN=observer)
 if with_profile:value['SERVICE_LASSO_BUNDLE_CUSTODY']=profile.read_text()
 return value

def start(with_profile=True,canonical_mode=False):
 global owner,api
 command=([canonical,'serve','--workspace-root',work,'--services-root',catalog,'--noautostart'] if canonical_mode else [tool('gateway'),work,catalog,tool('process-custodian'),tool('api')])
 owner=subprocess.Popen(command,env=env(with_profile),stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE)
 q=queue.Queue();threading.Thread(target=lambda:q.put(owner.stdout.readline(8192)),daemon=True).start();line=q.get(timeout=20)
 if not line:raise AssertionError('gateway exited: '+owner.stderr.read(8192).decode())
 ready=json.loads(line);assert ready['event']=='ready';api=urlsplit(ready['api'])

def close():
 global owner
 if owner:
  if owner.poll() is None:owner.stdin.close()
  assert owner.wait(timeout=20)==0
  owner.stdout.close();owner.stderr.close();owner=None

def request(path='/api/health',body=None):
 c=http.client.HTTPConnection(api.hostname,api.port,timeout=2)
 try:
  c.request('GET' if body is None else 'POST',path,body=None if body is None else json.dumps(body),headers={'Authorization':'Bearer '+admin,'Content-Type':'application/json'});r=c.getresponse();r.read(262144);return r.status==200
 finally:c.close()

def retire(ok):
 p=subprocess.run([fixture,'retire',profile,folder/'unused'],env=mini,capture_output=True,timeout=10);assert (p.returncode==0)==ok

def current_component(name):
 assert sys.platform=='linux'
 children={raw for path in Path(f'/proc/{owner.pid}/task').glob('*/children') for raw in path.read_text().split()}
 for raw in children:
  pid=int(raw)
  try:fd=os.pidfd_open(pid)
  except ProcessLookupError:continue
  try:
   parent=int(Path(f'/proc/{pid}/stat').read_text().rsplit(')',1)[1].split()[1]);exe=Path(f'/proc/{pid}/exe').resolve(strict=True)
   if parent==owner.pid and exe==tool(name):return fd
  except (FileNotFoundError,ProcessLookupError):pass
  os.close(fd)
 raise AssertionError('actual owned component unavailable')
try:
 if required:
  editor_catalog=root/'editor-catalog';editor_workspace=root/'editor-workspace'
  editor_source=root/'editor-source';(editor_source/'demo').mkdir(parents=True,mode=0o700);(editor_source/'demo/service.json').write_text(json.dumps({'id':'demo','name':'Demo','executable':str(tool('process-fixture')),'args':['sleep']}))
  p=subprocess.run([tool('gateway'),'--prepare-editor',editor_source,editor_catalog,editor_workspace],env=env(False),capture_output=True,timeout=10)
  assert p.returncode and b'required artifact lifetime custody is unavailable' in p.stderr and not p.stdout and not editor_catalog.exists() and not editor_workspace.exists()
  editor_workspace.mkdir(mode=0o700)
  p=subprocess.run([tool('gateway'),'--prepare-editor',editor_source,editor_catalog,editor_workspace],env=env(),capture_output=True,timeout=10)
  assert p.returncode==0 and json.loads(p.stdout)=={'prepared':True} and editor_catalog.is_dir() and editor_workspace.is_dir()
  before=list(work.iterdir())
  p=subprocess.run([tool('gateway'),work,catalog,tool('process-custodian'),tool('api')],env=env(False),input=b'',capture_output=True,timeout=10)
  assert p.returncode and not p.stdout and list(work.iterdir())==before
  for name,args in [('api',['1'])]:
   p=subprocess.run([tool(name),*args],env=mini,input=b'',capture_output=True,timeout=10);assert p.returncode and b'required artifact lifetime custody is unavailable' in p.stderr
  launch={'Launch':{'program':str(tool('process-fixture')),'lease_path':None,'args':['sleep'],'cwd':str(root),'env':{},'ports':[],'health':None,'log_capacity':1024,'startup_timeout_ms':1500}}
  p=subprocess.run([tool('process-custodian')],env=mini,input=(json.dumps(launch)+'\n').encode(),capture_output=True,timeout=10);assert p.returncode and json.loads(p.stdout)=={'snapshot':None,'error':'required artifact lifetime custody is unavailable'}
 else:
  start(False);assert request();close();work=root/'profile-workspace';work.mkdir(mode=0o700)
 canonical=binary/('service-lasso'+('.exe' if os.name=='nt' else ''))
 canonical_qualified=canonical.exists() and (binary/'core-components.json').is_file() and (binary/'core-provenance.json').is_file()
 if canonical_qualified:
  private_payload=root/'payload';shutil.copytree(binary,private_payload);private_payload.chmod(0o700);canonical=private_payload/canonical.name
  if required:
   p=subprocess.run([canonical,'serve','--workspace-root',work,'--services-root',catalog,'--noautostart'],env=env(False),input=b'',capture_output=True,timeout=10);assert p.returncode and not p.stdout and not list(work.iterdir())
  work=root/'canonical-workspace'
  start(canonical_mode=True);assert request();retire(False);close();work=root/'gateway-workspace';work.mkdir(mode=0o700)
 if sys.platform=='linux':
  other=root/'other-control';other.mkdir(mode=0o700);second=other/'second.json';subprocess.run([fixture,'create',other,second],env=mini,check=True,stdout=subprocess.DEVNULL)
  for label,value in [('omitted',None),('mismatched',second.read_text())]:
   wrapper=root/('api-'+label)
   wrapper.write_text('#!'+sys.executable+'\nimport os,sys\ne=dict(os.environ)\n'+('e.pop("SERVICE_LASSO_BUNDLE_CUSTODY",None)' if value is None else 'e["SERVICE_LASSO_BUNDLE_CUSTODY"]='+repr(value))+'\nos.execve('+repr(str(tool('api')))+',["lasso-api",*sys.argv[1:]],e)\n');wrapper.chmod(0o700)
   rejected=root/('rejected-'+label);rejected.mkdir(mode=0o700)
   p=subprocess.run([tool('gateway'),rejected,catalog,tool('process-custodian'),wrapper],env=env(),input=b'',capture_output=True,timeout=15)
   assert p.returncode and not p.stdout, 'gateway admitted '+label+' child custody'
 if sys.platform=='linux':
  demo=catalog/'demo';demo.mkdir(mode=0o700);effect=root/'external-effect.json';program=root/'external.py'
  program.write_text('import os,time,json\nfrom pathlib import Path\nPath('+repr(str(effect))+').write_text(json.dumps({"privateProfileAbsent":"SERVICE_LASSO_BUNDLE_CUSTODY" not in os.environ}))\ntime.sleep(60)\n')
  (demo/'service.json').write_text(json.dumps({'id':'demo','name':'Demo','executable':str(Path(sys.executable).resolve(strict=True)),'args':[str(program)]}))
 start();assert request();record=json.loads((work/'.service-lasso/native-instance.json').read_text());assert record['artifactTag']==tag;retire(False)
 if sys.platform=='linux':
  assert request('/api/services/demo/start',{'confirm':True})
  deadline=time.monotonic()+10
  while not effect.exists() and time.monotonic()<deadline:time.sleep(.01)
  assert json.loads(effect.read_text())=={'privateProfileAbsent':True}
  custodian_fd=current_component('process-custodian')
  worker_fd=current_component('api');signal.pidfd_send_signal(worker_fd,signal.SIGKILL);os.close(worker_fd);worker_fd=None
  end=time.monotonic()+15
  while time.monotonic()<end:
   try:
    if request():break
   except (OSError,http.client.HTTPException):pass
   time.sleep(.05)
  else:raise AssertionError('policy restart deadline')
  worker_fd=current_component('api');signal.pidfd_send_signal(worker_fd,signal.SIGSTOP)
  signal.pidfd_send_signal(custodian_fd,signal.SIGSTOP)
  owner.kill();owner.wait(timeout=10);owner.stdin.close();owner.stdout.close();owner.stderr.close();owner=None
  retire(False)
  signal.pidfd_send_signal(worker_fd,signal.SIGCONT);assert select.select([worker_fd],[],[],10)[0];os.close(worker_fd);worker_fd=None
  retire(False)
  signal.pidfd_send_signal(custodian_fd,signal.SIGCONT);assert select.select([custodian_fd],[],[],10)[0];os.close(custodian_fd);custodian_fd=None
 close();retire(True);passed=True
 print(json.dumps(dict(classification='generated-real-native-artifact-lifetime',requiredMode=required,actualRuntimeMembers=['gateway','api'],custodianRequiredRefusal=required,editorPreparationGuard=required,canonicalRuntime=canonical_qualified,policyRestart=sys.platform=='linux',parentLossRetention=sys.platform=='linux',actualServiceHandoff=sys.platform=='linux',externalProfileAbsent=sys.platform=='linux',selectionAuthorized=False)))
finally:
 if custodian_fd is not None:
  signal.pidfd_send_signal(custodian_fd,signal.SIGCONT);os.close(custodian_fd)
 if worker_fd is not None:
  signal.pidfd_send_signal(worker_fd,signal.SIGCONT);os.close(worker_fd)
 if owner and owner.poll() is None:close()
 if passed:shutil.rmtree(root)
 else:print('Retained controlled fixture',root,file=sys.stderr)
