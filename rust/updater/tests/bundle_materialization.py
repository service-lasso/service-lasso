"""Generated actual-archive process-kill and held materialization qualification."""
import hashlib,json,os,queue,shutil,subprocess,sys,tempfile,threading
from pathlib import Path
if not __debug__ or len(sys.argv)!=6:raise SystemExit('fixture, release, archive, source and version required')
fixture,release,archive=map(lambda s:Path(s).resolve(strict=True),sys.argv[1:4]);source,version=sys.argv[4:]
root=Path(tempfile.mkdtemp(prefix='native-materialization-'));root.chmod(0o700);passed=False;cases=0
mini={k:v for k,v in os.environ.items() if k in ['SystemRoot','SYSTEMROOT','TEMP','TMP']};mini['PATH']=''
def args(home,mode):return [fixture,release,archive,source,version,home,mode]
def run(home,ok=True,mode='prepare'):
 p=subprocess.run(args(home,mode),env=mini,capture_output=True,timeout=30);assert (p.returncode==0)==ok,p.stderr[:160]
 return json.loads(p.stdout) if ok else None
def home(name):
 p=root/name;p.mkdir(mode=0o700);return p
def state(p):
 return {str(f.relative_to(p)):(f.stat().st_ino,f.stat().st_mode,hashlib.sha256(f.read_bytes()).hexdigest()) for f in p.rglob('*') if f.is_file()}
try:
 p=home('normal');first=run(p);directory=Path(first['directory']);assert directory.is_dir() and first['selectionAuthorized'] is False
 second=run(p,mode='prepare-live-modes' if os.name=='posix' else 'prepare');assert second['permissionDriftRefusals']==(12 if os.name=='posix' else 0);assert second['directory']!=first['directory'] and directory.is_dir();cases+=1
 for phase in ['Intent','Directory','FileIdentity','Copied','Complete']:
  p=home('kill-'+phase);child=subprocess.Popen(args(p,'prepare:'+phase),env=mini,stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE)
  try:
   lines=queue.Queue();threading.Thread(target=lambda:lines.put(child.stdout.readline(4096)),daemon=True).start();assert json.loads(lines.get(timeout=30))=={'phase':phase};child.kill();child.wait(timeout=10)
  finally:
   if child.poll() is None:child.kill();child.wait(timeout=10)
   child.stdin.close();child.stdout.close();child.stderr.close()
  before=state(p)
  if phase=='Complete':assert run(p)['selectionAuthorized'] is False
  else:run(p,False);assert state(p)==before
  cases+=1
 for kind in ['modified','replacement','unknown','missing-lease','marker-modified','directory-replaced']+(['missing-executable','metadata-executable','special-mode'] if os.name=='posix' else []):
  p=home(kind);receipt=run(p);directory=Path(receipt['directory']);victim=directory/'lasso-api'
  if kind=='modified':victim.chmod(0o600);raw=bytearray(victim.read_bytes());raw[-1]^=1;victim.write_bytes(raw)
  elif kind=='replacement':raw=victim.read_bytes();victim.rename(directory/'retained-original');victim.write_bytes(raw);victim.chmod(0o500)
  elif kind=='missing-executable':victim.chmod(0o400)
  elif kind=='metadata-executable':(directory/'core-components.json').chmod(0o500)
  elif kind=='special-mode':victim.chmod(0o4500)
  elif kind=='unknown':(directory/'foreign').write_bytes(b'unknown retained bytes')
  elif kind=='missing-lease':(directory/'.bundle-lifetime.json').rename(directory/'retained-lease')
  elif kind=='marker-modified':
   marker=directory/'.bundle-lifetime.json';marker.chmod(0o600);value=json.loads(marker.read_text());value['releaseFingerprint']='0'*64;marker.write_text(json.dumps(value))
  else:directory.rename(directory.with_name(directory.name+'-retained'));directory.mkdir(mode=0o700)
  before=state(p);run(p,False);assert state(p)==before;cases+=1
 passed=True;print(json.dumps(dict(classification='generated-actual-bundle-materialization',sourceRevision=source,cases=cases,selectionAuthorized=False,runtimeEffectsVerified=False)))
finally:
 if passed:shutil.rmtree(root)
 else:print('Retained controlled materialization fixture',root,file=sys.stderr)
