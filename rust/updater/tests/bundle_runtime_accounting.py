"""Generated runtime accounting only; no production or prior-reader admission."""
import hashlib,json,os,queue,shutil,subprocess,sys,tempfile,threading
from pathlib import Path
if not __debug__ or len(sys.argv)!=5:raise SystemExit('fixture, old owner, release and archive required')
fixture,old,release,archive=map(lambda p:Path(p).resolve(strict=True),sys.argv[1:]);identity=json.loads(release.read_text())
root=Path(tempfile.mkdtemp(prefix='native-runtime-accounting-',dir=Path.home()));root.chmod(0o700);passed=False
mini={k:v for k,v in os.environ.items() if k in ['SystemRoot','SYSTEMROOT','TEMP','TMP']};mini['PATH']=''
def args(exe,home,mode):return [exe,release,archive,identity['sourceCommit'],identity['version'],home,mode]
def run(home,mode,ok=True,exe=fixture):
 p=subprocess.run(args(exe,home,mode),env=mini,capture_output=True,timeout=60)
 assert (p.returncode==0)==ok,p.stderr[:160]
 return json.loads(p.stdout) if ok else None
def home(name):
 p=root/name;p.mkdir(mode=0o700);return p
def state(p):return {str(f.relative_to(p)):hashlib.sha256(f.read_bytes()).hexdigest() for f in p.rglob('*') if f.is_file()}
try:
 assert hashlib.sha256(archive.read_bytes()).hexdigest()==identity['sha256']
 p=home('captured');receipt=run(p,'prepare-execute');assert receipt['runtimeAccountingNegativeRefusals']==2
 ledger=run(p,'inspect-runtime')['runtimeCustody'];assert ledger['schemaVersion']==1 and len(ledger['rows'])==1
 tag,row=next(iter(ledger['rows'].items()));assert row['binding']['artifactTag']==tag and row['binding']['workspaceId'] and row['profile']['releaseFingerprint']==row['releaseFingerprint']
 before=state(p);run(p,'status',False,old);assert state(p)==before
 run(p,'remove-runtime');before=state(p);run(p,'status',False);assert state(p)==before
 p=home('uncertain');child=subprocess.Popen(args(fixture,p,'prepare-runtime-intent'),env=mini,stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE)
 try:
  lines=queue.Queue();threading.Thread(target=lambda:lines.put(child.stdout.readline(4096)),daemon=True).start();assert json.loads(lines.get(timeout=40))=={'phase':'RuntimeIntent'}
  child.kill();child.wait(timeout=10)
 finally:
  if child.poll() is None:child.kill();child.wait(timeout=10)
  child.stdin.close();child.stdout.close();child.stderr.close()
 assert not (p/'generated-runtime-workspace').exists()
 ledger=run(p,'inspect-runtime')['runtimeCustody'];assert len(ledger['rows'])==1 and next(iter(ledger['rows'].values()))['binding'] is None
 before=state(p);run(p,'status',False,old);assert state(p)==before
 run(p,'prepare-runtime-intent',False)
 assert run(p,'inspect-runtime')['runtimeCustody']==ledger and not (p/'generated-runtime-workspace').exists()
 assert hashlib.sha256(archive.read_bytes()).hexdigest()==identity['sha256']
 passed=True;print(json.dumps(dict(classification='generated-runtime-custody-accounting',sourceRevision=identity['sourceCommit'],archiveSha256=identity['sha256'],cases=['actual-same-socket-owner-capture','duplicate-intent-and-capture-refused','old-bundle-owner-refusal','missing-runtime-document-refusal','interrupted-intent-retained-no-runtime','uncertain-intent-blocks-new-intent'],productionAdmission=False,selectionAuthorized=False)))
finally:
 if passed:shutil.rmtree(root)
 else:print('Retained controlled runtime accounting fixture',root,file=sys.stderr)
