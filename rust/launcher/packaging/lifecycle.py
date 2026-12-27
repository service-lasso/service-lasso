"""Actual archive-bound canonical lifecycle qualification; never production admission."""
import argparse,http.client,json,os,queue,shutil,signal,socket,subprocess,sys,tempfile,threading,time
from qualify import verify
from launch_failure import phase
from pathlib import Path
p=argparse.ArgumentParser();p.add_argument('--directory',required=True,type=Path);p.add_argument('--version',required=True);p.add_argument('--source-revision',required=True);p.add_argument('--target',required=True);p.add_argument('--archive-sha256',required=True);p.add_argument('--fixture',required=True,type=Path);a=p.parse_args()
held=verify(a.directory,a.version,a.source_revision,a.target,a.archive_sha256)
home=Path(tempfile.mkdtemp(prefix='native-start-restart-',dir=Path.home())).resolve();installed=home/'installed';installed.mkdir(mode=0o700)
for name,(raw,mode)in held.items():(installed/name).write_bytes(raw);(installed/name).chmod(mode)
exe=installed/('service-lasso.exe'if os.name=='nt'else'service-lasso');services=home/'services';(services/'demo').mkdir(parents=True);fixture=a.fixture.resolve(strict=True);(services/'demo/service.json').write_text(json.dumps({'id':'demo','name':'Demo','executable':str(fixture),'args':['sleep']}));staging=home/'staging';staging.mkdir(mode=0o700);workspace=home/'workspace'
env={'PATH':'','HOME':str(home),'SERVICE_LASSO_API_TOKEN':'proof-owner-000000000000000000000000000000','LASSO_OBSERVER_TOKEN':'proof-reader-00000000000000000000000000000','SERVICE_LASSO_PORT':'0','TMPDIR':str(staging),'TEMP':str(staging),'TMP':str(staging)}
for name in ['SystemRoot','SYSTEMROOT']:
 if name in os.environ:env[name]=os.environ[name]
passed=False;recovery=False
base=['--workspace-root',str(workspace),'--services-root',str(services),'--json'];children=[]
def invoke(mode,extra=(),selected=None):return subprocess.run([str(exe),mode,*base,*extra],env=selected or env,stdin=subprocess.DEVNULL,capture_output=True,text=True,timeout=45)
def launch(mode,extra=(),selected=None):
 child=subprocess.Popen([str(exe),mode,*base,*extra],env=selected or env,stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True);children.append(child);lines=queue.Queue();threading.Thread(target=lambda:[lines.put(line)for line in child.stdout],daemon=True).start();data='';until=time.monotonic()+25
 while time.monotonic()<until:
  try:data+=lines.get(timeout=.2)
  except queue.Empty:
   if child.poll()is not None:raise AssertionError((mode,'early_exit',phase(child.stderr.buffer)))
   continue
  try:value=json.loads(data);break
  except json.JSONDecodeError:pass
 else:raise AssertionError(('readiness_timeout',mode))
 if value.get('ok') is not True or value.get('apiReachable') is not True:
  raise AssertionError((mode,'launch_failed',phase(child.stderr.buffer)))
 return child,value,lines

def request(api,path,body=None):
 c=http.client.HTTPConnection(api.removeprefix('http://'),timeout=5);headers={'x-service-lasso-admin-token':env['SERVICE_LASSO_API_TOKEN']}
 if body is not None:headers['content-type']='application/json'
 c.request('POST'if body is not None else'GET',path,None if body is None else json.dumps(body),headers);r=c.getresponse();data=json.loads(r.read());c.close();assert r.status==200,(r.status,data);return data

def mcp_policy(api,status,code):
 c=http.client.HTTPConnection(api.removeprefix('http://'),timeout=5)
 try:
  c.request('GET','/api/mcp');r=c.getresponse();body=json.loads(r.read())
  assert r.status==status and body.get('error')==code,(r.status,body.get('error'))
 finally:c.close()

from checkpoint import checkpoint
try:
 first,started,first_lines=launch('start',selected={**env,'SERVICE_LASSO_MCP_MODE':'disabled'});assert started['action']=='start'and started['outcome']=='started'and started['startedServices']==[],started
 mcp_policy(started['apiUrl'],404,'mcp_disabled')
 assert request(started['apiUrl'],'/api/dashboard')['summary']['servicesRunning']==0
 if sys.platform=='linux':
  gateway=started['ownerPid'];owned=[]
  try:
   for pid in {pid for file in Path(f'/proc/{gateway}/task').glob('*/children')for pid in file.read_text().split()}:
    descriptor=os.pidfd_open(int(pid))
    try:
     process=Path('/proc')/pid;image=(process/'exe').resolve(strict=True)
     if image.name=='lasso-api' and image.is_relative_to(staging):
      assert int((process/'stat').read_text().split()[3])==gateway
      owned.append(descriptor);descriptor=None
    finally:
     if descriptor is not None:os.close(descriptor)
   assert len(owned)==1,len(owned)
   signal.pidfd_send_signal(owned[0],signal.SIGKILL)
  finally:
   for descriptor in owned:os.close(descriptor)
  until=time.monotonic()+10
  while time.monotonic()<until:
   try:
    if request(started['apiUrl'],'/api/runtime/instance')['instance']['instanceId']==started['instanceId']:break
   except Exception:pass
   time.sleep(.05)
  else:raise AssertionError('policy recovery did not restore the bound instance before deadline')
  recovery=True
 already=invoke('start');assert already.returncode==0 and json.loads(already.stdout)['outcome']=='already_running'and json.loads(already.stdout)['instanceId']==started['instanceId'],(already.stdout,already.stderr)
 observer={k:v for k,v in env.items()if k!='SERVICE_LASSO_API_TOKEN'}
 before=checkpoint(workspace,live=True)
 for mode in ['start','restart']:
  denied=invoke(mode,selected=observer);assert denied.returncode==1 and json.loads(denied.stdout)['ok']is False and json.loads(denied.stdout)['action']==mode,(denied.stdout,denied.stderr)
 assert before==checkpoint(workspace,live=True),'refused lifecycle changed workspace'
 for port,extra in [('invalid',[]),('65536',[]),('0',['--port-policy','fixed'])]:
  before=checkpoint(workspace,live=True);denied=invoke('restart',extra,{**env,'SERVICE_LASSO_PORT':port});assert denied.returncode==1 and json.loads(denied.stdout)['ok']is False and json.loads(denied.stdout)['blockers']==['runtime:launch_preflight_refused'],(denied.stdout,denied.stderr)
  assert request(started['apiUrl'],'/api/runtime/instance')['instance']['instanceId']==started['instanceId']
  assert before==checkpoint(workspace,live=True),'invalid restart launch changed owner/checkpoint'
 request(started['apiUrl'],'/api/services/demo/start',{'confirm':True});assert request(started['apiUrl'],'/api/dashboard')['summary']['servicesRunning']==1
 for profile in [{'LASSO_SUPERVISED_HTTP':'start-v1'},{'LASSO_SUPERVISED_HTTP':'resume-v1'},{'LASSO_BROKER_WORKSPACE':'1'},{'LASSO_OWNED_BROKER_CACHE':'unavailable'},{'LASSO_OWNED_BROKER_CATALOG':'unavailable'},{'LASSO_MCP_READ_TOKEN':env['SERVICE_LASSO_API_TOKEN']},{'LASSO_MCP_AUDIT_TOKEN':env['LASSO_OBSERVER_TOKEN']},{'LASSO_BROWSER_SESSION_TTL_SECONDS':'0'},{'LASSO_WRITABLE_CATALOG':'invalid'},{'LASSO_VIEWER_INGRESS_PUBLIC_KEY':'invalid'},{'LASSO_BROKER_STATUS_TARGET':'http://127.0.0.1:1'}]:
  before=checkpoint(workspace,live=True,demo=True);denied=invoke('restart',selected={**env,**profile});value=json.loads(denied.stdout)
  assert denied.returncode==1 and value['ok']is False and value['blockers']==['runtime:launch_preflight_refused'],(denied.stdout,denied.stderr)
  assert request(started['apiUrl'],'/api/runtime/instance')['instance']['instanceId']==started['instanceId']
  assert request(started['apiUrl'],'/api/dashboard')['summary']['servicesRunning']==1
  assert before==checkpoint(workspace,live=True,demo=True),'bad profile restart changed live owner or checkpoint'
 second,restarted,second_lines=launch('restart',selected={**env,'SERVICE_LASSO_MCP_MODE':'invalid'});assert restarted['action']=='restart'and restarted['outcome']=='restarted'and restarted['instanceId']!=started['instanceId']and restarted['stoppedServices']==['demo']and restarted['startedServices']==[],restarted
 mcp_policy(restarted['apiUrl'],503,'invalid_mcp_mode')
 assert first.wait(timeout=15)==0,first.stderr.read();assert (not recovery or 'recovered'in first.stderr.read());assert request(restarted['apiUrl'],'/api/dashboard')['summary']['servicesRunning']==0
 request(restarted['apiUrl'],'/api/services/demo/start',{'confirm':True})
 occupied_restart=socket.socket();occupied_restart.bind(('127.0.0.1',0));occupied_restart.listen();blocked_port=occupied_restart.getsockname()[1]
 denied=invoke('restart',['--port',str(blocked_port),'--port-policy','fixed']);blocked_value=json.loads(denied.stdout)
 assert denied.returncode==1 and blocked_value['ok']is False and blocked_value['action']=='restart'and blocked_value['stoppedServices']==['demo']and blocked_value['stopMode']=='online'and blocked_value['blockers']==['runtime:launch_unconfirmed'],(denied.stdout,denied.stderr)
 occupied_restart.close();assert second.wait(timeout=15)==0,second.stderr.read()
 stopped=invoke('stop');assert stopped.returncode==0 and json.loads(stopped.stdout)['outcome']=='already_stopped',(stopped.stdout,stopped.stderr)
 time.sleep(.05);assert first_lines.empty()and second_lines.empty(),'lifecycle stdout contains later events'
 assert not(workspace/'.service-lasso/native-instance.json').exists()and not(workspace/'.service-lasso/workspace-command.lock').exists()
 occupied=socket.socket();occupied.bind(('127.0.0.1',0));occupied.listen();port=occupied.getsockname()[1];before=checkpoint(workspace);refused=invoke('start',['--port',str(port),'--port-policy','fixed']);assert refused.returncode==1 and json.loads(refused.stdout)['ok']is False,(refused.stdout,refused.stderr);assert before==checkpoint(workspace),'fixed-port refusal changed stopped checkpoint';occupied.close()
 free=socket.socket();free.bind(('127.0.0.1',0));port=free.getsockname()[1];free.close();third,explicit,third_lines=launch('start',['--port',str(port),'--port-policy','fixed'],{**env,'SERVICE_LASSO_PORT':'invalid-env-must-be-overridden'});assert explicit['apiPort']==port
 assert invoke('stop').returncode==0;assert third.wait(timeout=15)==0
 assert not list(staging.iterdir())
 passed=True
 report={'status':'PASS','sourceRevision':a.source_revision,'archiveSha256':a.archive_sha256,'target':a.target,'policyRecoveryStreamChecked':recovery,'fixtureDisposition':'removed-after-proof','fixture':str(home),'actualCases':['disabled-http-mcp','invalid-http-mcp-after-restart','start-foreground','authenticated-already-running','observer-start-and-restart-no-mutation','invalid-env-overflow-fixed-zero-restart-preserves-owner','live-service-before-restart','bad-profile-restart-preserves-live-demo','confirmed-restart-new-instance-stops-demo','durable-autostart-disabled-preserved','confirmed-stop','single-stdout-document-including-actual-policy-recovery','valid-restart-occupied-fixed-destination-stopped-checkpoint','fixed-occupied-start-refusal-stable-checkpoint','explicit-port-overrides-invalid-env','staging-clean'],'baselineBootstrap':'not-adopted-fresh-native-policy-remains-disabled'}
finally:
 for child in children:
  if child.poll()is None:
   if child.stdin and not child.stdin.closed:child.stdin.close()
   try:child.wait(timeout=20)
   except subprocess.TimeoutExpired:child.terminate();child.wait(timeout=20)

 if passed:
  for child in children:
   for stream in [child.stdin,child.stdout,child.stderr]:
    if stream and not stream.closed:stream.close()
  shutil.rmtree(home)
 else:print('Retained fixture: '+str(home),file=sys.stderr)
if passed:print(json.dumps(report))
