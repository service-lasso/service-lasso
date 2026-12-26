"""Generated exact-owner retirement; production and host adoption remain separate."""
import hashlib,json,os,queue,shutil,subprocess,sys,tempfile,threading
from pathlib import Path
if not __debug__ or len(sys.argv)!=4:raise SystemExit('fixture, release and archive required')
fixture,release,archive=map(lambda p:Path(p).resolve(strict=True),sys.argv[1:]);identity=json.loads(release.read_text())
source_root=Path(__file__).resolve().parents[3]
def git(*args):return subprocess.check_output(['git',*args],cwd=source_root,text=True).strip()
source_head=git('rev-parse','HEAD');assert not git('status','--porcelain')
fixture_digest=hashlib.sha256(fixture.read_bytes()).hexdigest()
root=Path(tempfile.mkdtemp(prefix='sl-ret-',dir=Path.home()));root.chmod(0o700);passed=False
mini={k:v for k,v in os.environ.items() if k in ['SystemRoot','SYSTEMROOT','TEMP','TMP']};mini['PATH']=''
def args(home,mode):return [fixture,release,archive,identity['sourceCommit'],identity['version'],home,mode]
def run(home,mode,ok=True):
 p=subprocess.run(args(home,mode),env=mini,capture_output=True,timeout=75);assert (p.returncode==0)==ok,p.stderr[:240]
 return json.loads(p.stdout) if ok else None
def home(name):
 p=root/name;p.mkdir(mode=0o700);return p
def payload(directory):return {f.name:hashlib.sha256(f.read_bytes()).hexdigest() for f in directory.iterdir() if f.is_file()}
try:
 assert hashlib.sha256(archive.read_bytes()).hexdigest()==identity['sha256']
 p=home('cycles');residual=[]
 for cycle in range(10):
  receipt=run(p,'prepare-execute-retire');retired=receipt['retirement'];directory=Path(receipt['directory'])
  assert retired['removedPayloads']==6 and retired['profileTag']
  if os.name=='nt':
   assert retired['residualDirectory']==str(directory) and set(payload(directory))=={'.bundle-lifetime.json'}
   assert json.loads((directory/'.bundle-lifetime.json').read_text())['retired'] is True;residual.append(str(directory))
  else:assert retired['residualDirectory'] is None and not directory.exists()
  assert run(p,'inspect-runtime')['runtimeCustody']['rows']=={}
  print('controlled retirement cycle',cycle+1,file=sys.stderr,flush=True)
 for kind in ['collision','unknown','tamper','late']:
  p=home(kind);receipt=run(p,'prepare-execute-retire-'+kind);assert receipt['retirementRefused'] and receipt['retirement'] is None
  directory=Path(receipt['directory']);before=payload(directory);assert len(before)==2 if kind=='late' else len(before)>6
  run(p,'prepare-runtime-intent',False);assert payload(directory)==before
  assert json.loads((directory/'.bundle-lifetime.json').read_text())['retired'] is (kind=='late')
 for phase in ['Intent','Fenced','PayloadRemoved','Committed']:
  p=home(phase);child=subprocess.Popen(args(p,'prepare-execute-retire:'+phase),env=mini,stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE)
  try:
   lines=queue.Queue();threading.Thread(target=lambda:lines.put(child.stdout.readline(4096)),daemon=True).start();assert json.loads(lines.get(timeout=75))=={'phase':phase}
   child.kill();child.wait(timeout=10)
  finally:
   if child.poll() is None:child.kill();child.wait(timeout=10)
   child.stdin.close();child.stdout.close();child.stderr.close()
  ledger=run(p,'inspect-runtime')['runtimeCustody']
  if phase=='Committed':
   assert ledger['rows']=={};assert run(p,'prepare-execute-retire')['retirement']['removedPayloads']==6
  else:
   assert len(ledger['rows'])==1 and next(iter(ledger['rows'].values()))['retiring'] is True
   before={str(d):payload(d) for d in p.glob('.bundle-runtime-*')};run(p,'prepare-runtime-intent',False)
   assert all(payload(Path(d))==v for d,v in before.items())
 assert hashlib.sha256(archive.read_bytes()).hexdigest()==identity['sha256']
 assert git('rev-parse','HEAD')==source_head and not git('status','--porcelain')
 assert hashlib.sha256(fixture.read_bytes()).hexdigest()==fixture_digest
 passed=True;print(json.dumps(dict(qualificationSourceRevision=source_head,fixtureSha256=fixture_digest,classification='generated-bound-runtime-retirement',archiveSha256=identity['sha256'],normalCycles=10,negativeCases=['held-lifetime-collision','unknown-payload','tampered-payload','late-member-after-payload-removal'],interruptionPhases=['Intent','Fenced','PayloadRemoved','Committed'],residualDirectories=residual,productionAdmission=False,selectionAuthorized=False)))
finally:
 if passed:shutil.rmtree(root)
 else:print('Retained controlled retirement fixture',root,file=sys.stderr)
