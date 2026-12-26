"""Generated two-archive selection, real canonical reuse and refusal proofs."""
import copy,gzip,hashlib,io,json,os,queue,shutil,subprocess,sys,tarfile,tempfile,threading,time
from pathlib import Path
if not __debug__ or len(sys.argv)!=7:raise SystemExit('fixture, prior owner, release1/archive1, release2/archive2 required')
fixture,prior,r1,a1,r2,a2=map(lambda s:Path(s).resolve(strict=True),sys.argv[1:]);releases=[json.loads(r1.read_text()),json.loads(r2.read_text())];inputs=[(r1,a1),(r2,a2)]
assert releases[0]['sequence']==1 and releases[1]['sequence']==2 and releases[0]['sha256']!=releases[1]['sha256']
for release,(_,archive)in zip(releases,inputs):assert hashlib.sha256(archive.read_bytes()).hexdigest()==release['sha256']
root=Path(tempfile.mkdtemp(prefix='native-bundle-selection-',dir=Path.home()));root.chmod(0o700);passed=False;cases=[]
mini={k:v for k,v in os.environ.items()if k in ['SystemRoot','SYSTEMROOT','TEMP','TMP']};mini['PATH']=''
def home(name):p=root/name;p.mkdir(mode=0o700);return p
def command(p,index,mode,selected=None):
 release,archive=selected or inputs[index];value=json.loads(release.read_text());return [fixture,release,archive,value['sourceCommit'],value['version'],p,mode]
def invoke(p,index,mode,ok=True,selected=None):
 result=subprocess.run(command(p,index,mode,selected),env=mini,capture_output=True,timeout=60);assert (result.returncode==0)==ok,(mode,result.stderr[:160]);return json.loads(result.stdout)if ok else result
def snapshot(p):return {str(f.relative_to(p)):(f.stat().st_ino,f.stat().st_mode,hashlib.sha256(f.read_bytes()).hexdigest())for f in p.rglob('*')if f.is_file()}
def pause(p,mode,selected=None):
 child=subprocess.Popen(command(p,1,mode,selected),env=mini,stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE);lines=queue.Queue();threading.Thread(target=lambda:lines.put(child.stdout.readline(4096)),daemon=True).start()
 try:return child,json.loads(lines.get(timeout=45))
 except BaseException:child.kill();child.wait(timeout=10);raise
def stop(child):
 if child.poll()is None:child.kill()
 child.wait(timeout=10);child.stdin.close();child.stdout.close();child.stderr.close()
def first(name):p=home(name);invoke(p,0,'select');return p
def fault(name,spawn_failure=False):
 identity=copy.deepcopy(releases[1]);identity['version']='0.1.0-fixture-'+name;identity['archiveName']='service-lasso-'+identity['version']+'-'+identity['target']+'.tar.gz';identity['url']='https://github.com/service-lasso/service-lasso/releases/download/'+identity['version']+'/'+identity['archiveName']
 with tarfile.open(a2,'r:gz')as tar:files={m.name:tar.extractfile(m).read()for m in tar.getmembers()}
 if spawn_failure:
  launcher='service-lasso'+('.exe'if os.name=='nt'else'');image=bytearray(files[launcher][:64])
  if identity['target'].startswith('darwin-'):image[16:20]=(1).to_bytes(4,'little');image[20:24]=(8).to_bytes(4,'little')
  elif identity['target'].startswith('win32-'):
   image=bytearray(200);image[:2]=b'MZ';image[60:64]=(64).to_bytes(4,'little');image[64:68]=b'PE\0\0';image[68:70]=(0xaa64 if identity['target'].endswith('arm64')else 0x8664).to_bytes(2,'little');image[84:86]=(112).to_bytes(2,'little');image[86:88]=(2).to_bytes(2,'little');image[88:90]=(0x20b).to_bytes(2,'little')
  files[launcher]=bytes(image)
 components=json.loads(files['core-components.json']);components['version']=identity['version'];files['core-components.json']=(json.dumps(components,separators=(',',':'))+'\n').encode();identity['componentManifestSha256']=hashlib.sha256(files['core-components.json']).hexdigest()
 provenance=json.loads(files['core-provenance.json']);provenance['version']=identity['version'];provenance['componentManifestSha256']=identity['componentManifestSha256'];provenance['files']={n:hashlib.sha256(b).hexdigest()for n,b in files.items()if n!='core-provenance.json'};files['core-provenance.json']=(json.dumps(provenance,separators=(',',':'))+'\n').encode()
 for n,b in files.items():identity['files'][n].update(size=len(b),sha256=hashlib.sha256(b).hexdigest())
 stream=io.BytesIO()
 with tarfile.open(fileobj=stream,mode='w',format=tarfile.USTAR_FORMAT)as tar:
  for n,b in sorted(files.items()):m=tarfile.TarInfo(n);m.size=len(b);m.mode=0o755 if identity['files'][n]['executable']else 0o644;tar.addfile(m,io.BytesIO(b))
 archive=root/identity['archiveName'];archive.write_bytes(gzip.compress(stream.getvalue(),mtime=0));identity.update(size=archive.stat().st_size,sha256=hashlib.sha256(archive.read_bytes()).hexdigest());release=root/(name+'.json');release.write_text(json.dumps(identity));return release,archive
try:
 p=first('positive');invoke(p,0,'execute-selected');before=snapshot(p);invoke(p,0,'select-retained');assert snapshot(p)==before
 value=invoke(p,1,'select');assert value['selected']['current']['sequence']==2 and value['selected']['prior']['sequence']==1
 invoke(p,1,'execute-selected');before=snapshot(p);invoke(p,0,'select-retained',False);assert snapshot(p)==before;cases.append('stale-lower-offer-refused')
 value=invoke(p,1,'rollback');assert value['selected']['current']['sequence']==1 and value['highestSequence']==2
 invoke(p,1,'execute-selected');before=snapshot(p);invoke(p,0,'select-retained');assert snapshot(p)==before;cases.append('two-version-native-upgrade-rollback-floor-and-repeat')
 result=subprocess.run([prior,*command(p,1,'recover')[1:]],env=mini,capture_output=True,timeout=30);assert result.returncode and snapshot(p)==before;cases.append('prior-bundle-owner-refuses-new-journal')
 for phase in ['Prepared','Reserved','TrialFinished','Committed']:
  p=first('kill-'+phase);child,event=pause(p,'select:'+phase)
  try:assert event=={'phase':phase}
  finally:stop(child)
  status=invoke(p,1,'status')['selected'];assert status['current']['sequence']==(2 if phase=='Committed'else 1);assert status['pending']==(phase in ['Reserved','TrialFinished'])
  if status['pending']:
   before=snapshot(p);invoke(p,1,'select',False);assert snapshot(p)==before
  elif phase=='Prepared':assert invoke(p,1,'select')['selected']['current']['sequence']==2
  cases.append('interruption-'+phase)
 p=first('missing-selection');invoke(p,0,'remove-selection');before=snapshot(p);invoke(p,0,'status',False);assert snapshot(p)==before;cases.append('missing-selection-marker-refusal')
 p=first('expired-offer');value=copy.deepcopy(releases[1]);value.update(issued=int(time.time())-3600,expires=int(time.time())-1);expired=root/'expired.json';expired.write_text(json.dumps(value));before=snapshot(p);invoke(p,1,'select',False,(expired,a2));assert snapshot(p)==before;cases.append('expired-offer-no-change')
 p=first('tampered-prior');invoke(p,1,'select');cache=p/('.bundle-'+releases[0]['sha256']+'.tar.gz');raw=bytearray(cache.read_bytes());raw[-1]^=1;cache.write_bytes(raw);before=snapshot(p);invoke(p,1,'rollback',False);assert snapshot(p)==before;cases.append('tampered-prior-not-rolled-back')
 for name,spawn_failure in [('rejected',False),('spawn',True)]:
  p=first(name);selected=fault(name,spawn_failure);invoke(p,1,'select',False,selected);status=invoke(p,1,'status');assert status['selected']['current']['sequence']==1 and not status['selected']['pending'] and status['highestSequence']==2;assert status['selected']['lastTrial']==('spawn_failed'if spawn_failure else'rejected');invoke(p,0,'execute-selected');cases.append('failed-'+name+'-preserves-native-prior')
 p=first('expiry-after-trial');value=copy.deepcopy(releases[1]);value.update(issued=int(time.time())-1,expires=int(time.time())+45);expiring=root/'expiring.json';expiring.write_text(json.dumps(value));child,event=pause(p,'select-expire',(expiring,a2))
 try:
  assert event=={'phase':'TrialFinished'};before=snapshot(p);invoke(p,1,'status',False);assert snapshot(p)==before;time.sleep(max(0,value['expires']-time.time()+1));out,err=child.communicate(input=b'continue\n',timeout=20);assert child.returncode and b'stale bundle release'in err
 finally:stop(child)
 status=invoke(p,1,'status');assert status['selected']['current']['sequence']==1 and status['selected']['pending'] and status['highestSequence']==2;before=snapshot(p);invoke(p,1,'execute-selected',False);assert snapshot(p)==before;cases.append('post-trial-expiry-and-concurrent-owner-refusal')
 p=first('post-trial-prior-tamper');child,event=pause(p,'select-expire')
 try:
  assert event=={'phase':'TrialFinished'};cache=p/('.bundle-'+releases[0]['sha256']+'.tar.gz');raw=bytearray(cache.read_bytes());raw[-1]^=1;cache.write_bytes(raw);before=snapshot(p);child.communicate(input=b'continue\n',timeout=20);assert child.returncode and snapshot(p)==before
 finally:stop(child)
 cases.append('post-trial-prior-revalidation')
 passed=True;print(json.dumps(dict(classification='generated-two-archive-selection',sources=[r['sourceCommit']for r in releases],archiveDigests=[r['sha256']for r in releases],actualCanonicalCycles=5,cases=cases,productionAdmission=False,selectionAuthorized=False)))
finally:
 if passed:shutil.rmtree(root)
 else:print('Retained controlled selection fixture',root,file=sys.stderr)
