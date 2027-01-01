"""Actual source-built distribution qualification. No production adoption."""
import argparse,copy,gzip,hashlib,http.client,io,json,os,queue,shutil,signal,subprocess,sys,tempfile,threading,time
import re
from pathlib import Path
MAX=512*1024*1024
ADMIN='qualification-owner-000000000000000000000000'
OBSERVER='qualification-reader-00000000000000000000000'
def digest(raw):return hashlib.sha256(raw).hexdigest()
def decode(raw):
 def pairs(items):
  value={}
  for key,item in items:
   if key in value:raise ValueError('duplicate_metadata')
   value[key]=item
  return value
 return json.loads(raw,object_pairs_hook=pairs)
def files(raw):
 with gzip.GzipFile(fileobj=io.BytesIO(raw))as zipped:payload=zipped.read(MAX+1)
 if len(payload)>MAX or len(payload)%512:raise ValueError('archive_limit')
 result={};offset=0
 while offset<len(payload):
  header=payload[offset:offset+512]
  if header==bytes(512):
   if len(payload)-offset<1024 or any(payload[offset:]):raise ValueError('archive_tail')
   return result
  if header[257:265]!=b'ustar\x0000'or header[156:157]!=b'0'or any(header[157:257])or any(header[345:500]):raise ValueError('archive_header')
  check=int(header[148:156].strip(b'\0 '),8)
  if check!=sum(header[:148])+256+sum(header[156:]):raise ValueError('archive_checksum')
  name=header[:100].split(b'\0')[0].decode('ascii');size=int(header[124:136].strip(b'\0 '),8);mode=int(header[100:108].strip(b'\0 '),8)
  if '/'in name or '\\'in name or name in result or not name or not 0<size<=256*1024*1024:raise ValueError('archive_entry')
  start=offset+512;end=start+size;next_offset=start+((size+511)//512)*512
  if next_offset>len(payload)or any(payload[end:next_offset]):raise ValueError('archive_bounds')
  result[name]=(payload[start:end],mode);offset=next_offset
 raise ValueError('archive_terminal')
def verify(directory,version,revision,target,pin):
 candidate=decode((directory/'candidate.json').read_bytes())
 if candidate['version']!=version or candidate['sourceRevision']!=revision or candidate['target']!=target or candidate['sha256']!=pin:raise ValueError('candidate_identity')
 name=candidate['archive']
 if Path(name).name!=name:raise ValueError('archive_name')
 raw=(directory/name).read_bytes()
 if len(raw)>256*1024*1024 or digest(raw)!=pin:raise ValueError('archive_pin')
 if(directory/'SHA256SUMS.txt').read_bytes()!=f'{pin}  {name}\n'.encode():raise ValueError('archive_sums')
 held=files(raw);suffix='.exe'if target.startswith('win32-')else'';names={'service-lasso'+suffix,'lasso-gateway'+suffix,'lasso-api'+suffix,'lasso-process-custodian'+suffix,'core-components.json','core-provenance.json'}
 if set(held)!=names:raise ValueError('archive_inventory')
 for name,(_,mode)in held.items():
  if mode!=(0o644 if name.endswith('.json')else 0o755):raise ValueError('archive_mode')
 manifest=decode(held['core-components.json'][0]);provenance=decode(held['core-provenance.json'][0])
 if digest(held['core-components.json'][0])!=candidate['componentManifestSha256']or manifest['version']!=version or manifest['sourceRevision']!=revision:raise ValueError('component_identity')
 for name,pin in manifest['components'].items():
  if digest(held[name+suffix][0])!=pin:raise ValueError('component_payload')
 if provenance['sourceRevision']!=revision or provenance['version']!=version or provenance['target']!=target or provenance['productionAdmission']is not False or provenance['languageRuntimes']!=[]:raise ValueError('provenance_identity')
 if provenance['files']!={name:digest(value[0])for name,value in held.items()if name!='core-provenance.json'}:raise ValueError('provenance_inventory')
 return held
class StartObservation:
 def __init__(self,revision,target,pin):
  self.source=revision if re.fullmatch(r'[0-9a-f]{40}',revision) else 'invalid'
  self.target=target if target in ('linux-x64','linux-arm64','win32-x64','win32-arm64') else 'invalid'
  self.archive=pin if re.fullmatch(r'[0-9a-f]{64}',pin) else 'invalid'
  try:self.driver=digest(Path(__file__).read_bytes())
  except OSError:self.driver='unavailable'
  self.stop='unavailable';self.stage='setup';self.failure='none';self.dashboard='unavailable';self.fixture='unavailable';self.tree='unavailable';self.owner='unavailable';self.staging='unavailable';self.cleanup='not-attempted';self.error='none'
 def fail(self,error):
  if self.failure=='none':
   self.failure=self.stage;self.error='timeout' if isinstance(error,TimeoutError) else 'other'
 def emit(self):
  row={'schema':'service-lasso.package-start-2800.v1','source':self.source,'target':self.target,'archiveSha256':self.archive,'driverSha256':self.driver,'stopMode':self.stop,'stage':self.stage,'firstFailure':self.failure,'errorCategory':self.error,'dashboardReported':self.dashboard,'fixtureStarted':self.fixture,'fixtureTreeExited':self.tree,'launcherExited':self.owner,'componentStaging':self.staging,'ownerCleanup':self.cleanup}
  try:print('PACKAGE_START_2800='+json.dumps(row,sort_keys=True),file=sys.stderr,flush=True)
  except Exception:pass

def finish_child(child,observation,pending):
 try:
  observation.cleanup='started'
  if child.poll()is None:
   if not child.stdin.closed:child.stdin.close()
   try:child.wait(timeout=20)
   except subprocess.TimeoutExpired:
    child.terminate()
    try:child.wait(timeout=20)
    except subprocess.TimeoutExpired:child.kill();child.wait();raise
  if child.poll()is not None:observation.owner='exited'
  observation.cleanup='completed'
 except BaseException as error:
  observation.cleanup='failed'
  if not pending:
   observation.stage='owner-cleanup';observation.fail(error)
   raise

def qualify(directory,version,revision,target,pin,fixture,cli=None):
 held=verify(directory,version,revision,target,pin);suffix='.exe'if target.startswith('win32-')else''
 with tempfile.TemporaryDirectory(prefix='native-core-proof-',dir=Path.home())as home:
  home=Path(home).resolve();installed=home/'installed';installed.mkdir(mode=0o700)
  for name,(raw,mode)in held.items():(installed/name).write_bytes(raw);(installed/name).chmod(mode)
  executable=installed/('service-lasso'+suffix);env={'PATH':'','HOME':str(home),'USERPROFILE':str(home),'SERVICE_LASSO_CANDIDATE_VERSION':'cannot-spoof-compiled-version'}
  for key in ['SystemRoot','SYSTEMROOT','TEMP','TMP']:
   if key in os.environ:env[key]=os.environ[key]
  staging=home/'staging';staging.mkdir(mode=0o700);env.update(TMPDIR=str(staging),TEMP=str(staging),TMP=str(staging))
  def clean_staging():assert not list(staging.iterdir()),'component_staging_leaked'
  for words in [['--version'],['--help']]:
   result=subprocess.run([str(executable),*words],cwd=home,env=env,capture_output=True,text=True,timeout=10);assert result.returncode==0,result.stderr
   if words==['--version']:assert result.stdout.strip()==version
  assert not(home/'workspace').exists()
  for words in [['unknown'],['serve','--unknown'],['serve','--port','0'],['serve','--port-policy','unknown']]:
   result=subprocess.run([str(executable),*words],cwd=home,env=env,capture_output=True,text=True,timeout=10);assert result.returncode!=0 and not result.stdout
  assert not(home/'workspace').exists()
  services=home/'services';(services/'demo').mkdir(parents=True)
  (services/'demo/service.json').write_text(json.dumps({'id':'demo','name':'Demo','executable':str(fixture),'args':['sleep']}))
  active={**env,'SERVICE_LASSO_API_TOKEN':ADMIN,'LASSO_OBSERVER_TOKEN':OBSERVER}
  observation=StartObservation(revision,target,pin)
  for stop in ['eof','signal','command']:
   observation.stop=stop;observation.stage='launch';observation.dashboard='unavailable';observation.fixture='unavailable';observation.tree='unavailable';observation.owner='unavailable';observation.staging='unavailable';observation.cleanup='not-attempted'
   try:
    child=subprocess.Popen([str(executable),'serve','--noautostart','--services-root',str(services),'--workspace-root',str(home/('workspace-'+stop))],env=active,cwd=home,stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True,creationflags=subprocess.CREATE_NEW_PROCESS_GROUP if os.name=='nt' else 0)
   except BaseException as error:
    observation.fail(error);observation.emit();raise
   lines=queue.Queue();threading.Thread(target=lambda:[lines.put(line)for line in child.stdout],daemon=True).start()
   host=None
   try:
    observation.stage='readiness'
    try:ready=json.loads(lines.get(timeout=20))
    except queue.Empty:
     if child.poll()is not None:raise AssertionError(('no_readiness',child.returncode,child.stderr.read()))
     raise
    host=ready['api'].removeprefix('http://')
    def request(path,body=None):
     observation.stage={'/api/health':'health','/api/dashboard':'dashboard','/api/services/demo/start':'start','/api/runtime/instance':'instance'}.get(path,'other-request')+'-connect'
     connection=http.client.HTTPConnection(host,timeout=5);headers={'x-service-lasso-admin-token':ADMIN}
     if body is not None:headers['content-type']='application/json'
     connection.request('POST'if body is not None else'GET',path,None if body is None else json.dumps(body),headers)
     observation.stage=observation.stage.removesuffix('-connect')+'-status'
     response=connection.getresponse();observation.stage=observation.stage.removesuffix('-status')+'-body'
     data=json.loads(response.read());connection.close();assert response.status==200,(path,response.status,data);return data
    assert request('/api/health')['api']['version']==version
    assert request('/api/dashboard')['summary']['servicesRunning']==0
    observation.dashboard='zero-running'
    request('/api/services/demo/start',{'confirm':True});assert request('/api/dashboard')['summary']['servicesRunning']==1
    observation.dashboard='one-running'
    observation.stage='cli-check'
    if cli:
     result=subprocess.run([str(cli),'--core-url',ready['api'],'service','list','--json'],env={**active,'SERVICE_LASSO_CORE_TOKEN':ADMIN},cwd=home,capture_output=True,text=True,timeout=15);assert result.returncode==0,result.stderr;assert 'demo'in result.stdout
    native_words=['--workspace-root',str(home/('workspace-'+stop)),'--services-root',str(services),'--json']
    observation.stage='instance-command'
    instance=subprocess.run([str(executable),'instance',*native_words],env=active,cwd=home,capture_output=True,text=True,timeout=15)
    assert instance.returncode==0,instance.stderr
    live=json.loads(instance.stdout);assert live['nativeBinding']==request('/api/runtime/instance')['nativeBinding']
    assert live['instance']['version']==version
    observer={k:v for k,v in active.items()if k!='SERVICE_LASSO_API_TOKEN'}
    observation.stage='observer-instance'
    read=subprocess.run([str(executable),'instance',*native_words],env=observer,cwd=home,capture_output=True,text=True,timeout=15)
    assert read.returncode==0 and json.loads(read.stdout)['nativeBinding']==live['nativeBinding']
    observation.stage='observer-stop'
    denied=subprocess.run([str(executable),'stop',*native_words],env=observer,cwd=home,capture_output=True,text=True,timeout=15)
    assert denied.returncode==1 and json.loads(denied.stdout)['ok']is False
    assert request('/api/dashboard')['summary']['servicesRunning']==1
    observation.stage='stop'
    if stop=='command':
     stopped=subprocess.run([str(executable),'stop',*native_words],env=active,cwd=home,capture_output=True,text=True,timeout=40)
     assert stopped.returncode==0,(stopped.stdout,stopped.stderr)
     assert json.loads(stopped.stdout)['outcome']=='stopped'and json.loads(stopped.stdout)['stoppedServices']==['demo']
    elif stop=='eof':child.stdin.close()
    else:child.send_signal(signal.CTRL_BREAK_EVENT if os.name=='nt'else signal.SIGTERM)
    observation.stage='owner-wait'
    assert child.wait(timeout=20)==0,(stop,child.returncode,child.stderr.read())
    observation.owner='exited';observation.stage='staging-check'
    clean_staging()
    observation.staging='verified'
    observation.stage='listener-check'
    try:
     connection=http.client.HTTPConnection(host,timeout=1);connection.request('GET','/api/health');connection.getresponse();raise AssertionError('listener survived')
    except (ConnectionError,OSError):pass
   except BaseException as error:
    observation.fail(error)
    raise
   finally:
    pending=sys.exc_info()[0] is not None
    try:finish_child(child,observation,pending)
    finally:observation.emit()
  negatives=0
  original=held['lasso-api'+suffix][0]
  for replacement in [b'changed'+original[7:],b'']:
   (installed/('lasso-api'+suffix)).write_bytes(replacement)
   result=subprocess.run([str(executable),'serve','--services-root',str(services),'--workspace-root',str(home/'must-not-exist')],env=active,cwd=home,capture_output=True,text=True,timeout=10);assert result.returncode!=0 and not(home/'must-not-exist').exists();negatives+=1;clean_staging()
  (installed/('lasso-api'+suffix)).write_bytes(original)
  # Coherent public resealing cannot replace the digest embedded in the image.
  manifest_path=installed/'core-components.json';manifest_raw=manifest_path.read_bytes();manifest=decode(manifest_raw)
  changed=b'changed'+original[7:];(installed/('lasso-api'+suffix)).write_bytes(changed);manifest['components']['lasso-api']=digest(changed)
  resealed=(json.dumps(manifest,separators=(',',':'),sort_keys=True)+'\n').encode();manifest_path.write_bytes(resealed)
  result=subprocess.run([str(executable),'serve','--services-root',str(services),'--workspace-root',str(home/'cannot-self-admit')],env={**active,'SERVICE_LASSO_COMPONENT_MANIFEST_SHA256':digest(resealed)},cwd=home,capture_output=True,text=True,timeout=10)
  assert result.returncode!=0 and not(home/'cannot-self-admit').exists();negatives+=1;clean_staging()
  (installed/('lasso-api'+suffix)).write_bytes(original);manifest_path.write_bytes(manifest_raw)
  bad=dict(active,SERVICE_LASSO_COMPONENT_MANIFEST_SHA256='0'*64)
  result=subprocess.run([str(executable),'--version'],env=bad,cwd=home,capture_output=True,text=True,timeout=10);assert result.returncode==0 and result.stdout.strip()==version
  return {'classification':'generated-native-core-distribution-qualification','productionAdmission':False,'sourceRevision':revision,'target':target,'archiveSha256':pin,'actualGateway':True,'actualCustodianService':True,'emptyPath':True,'teardown':['stdin-eof-owned-exit','signal-owned-exit','confirmed-command-stop'],'componentStagingCleanAfter':['normal','early-error','signal'],'tamperedComponentRefusals':negatives,'rustCli':({'sha256':digest(cli.read_bytes())}if cli else None),'remaining':['baseline-bootstrap-2454','configured-port-range-ledger','remaining-legacy-commands','published-release-qualification']}
if __name__=='__main__':
 p=argparse.ArgumentParser();p.add_argument('--directory',required=True,type=Path);p.add_argument('--version',required=True);p.add_argument('--source-revision',required=True);p.add_argument('--target',required=True);p.add_argument('--archive-sha256',required=True);p.add_argument('--fixture',required=True,type=Path);p.add_argument('--cli',type=Path);a=p.parse_args()
 try:print(json.dumps(qualify(a.directory,a.version,a.source_revision,a.target,a.archive_sha256,a.fixture,a.cli)))
 except Exception:
  print('PACKAGE_START_2800_RESULT=failed',file=sys.stderr)
  sys.exit(1)
