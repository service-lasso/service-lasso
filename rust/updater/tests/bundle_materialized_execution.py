"""Actual canonical execution from held retained materialization; no selection grant."""
import hashlib,json,os,shutil,subprocess,sys,tempfile
from pathlib import Path
if not __debug__ or len(sys.argv)!=7:raise SystemExit('fixture, guard fixture, release, archive, source and version required')
fixture,guard,release,archive=map(lambda s:Path(s).resolve(strict=True),sys.argv[1:5]);source,version=sys.argv[5:]
root=Path(tempfile.mkdtemp(prefix='native-materialization-execute-',dir=Path.home()));root.chmod(0o700);passed=False
mini={k:v for k,v in os.environ.items() if k in ['SystemRoot','SYSTEMROOT','TEMP','TMP']};mini['PATH']=''
try:
 identity=json.loads(release.read_text());assert identity['sourceCommit']==source and identity['version']==version
 assert hashlib.sha256(archive.read_bytes()).hexdigest()==identity['sha256']
 p=subprocess.run([fixture,release,archive,source,version,root,'prepare-execute'],env=mini,capture_output=True,timeout=60)
 receipt=json.loads(p.stdout) if p.returncode==0 else None
 assert receipt and receipt['generatedCanonicalExecution'] and receipt['selectionAuthorized'] is False and receipt['runtimeAccountingNegativeRefusals']==2,p.stderr[:160]
 profile=root/'retirement-profile.json';profile.write_text(json.dumps(receipt['profile']));profile.chmod(0o600)
 retired=subprocess.run([guard,'retire',profile,root/'unused'],env=mini,capture_output=True,timeout=10);assert retired.returncode==0,retired.stderr[:128]
 assert hashlib.sha256(archive.read_bytes()).hexdigest()==identity['sha256']
 passed=True
 print(json.dumps(dict(classification='generated-retained-materialization-canonical-execution',sourceRevision=source,archiveSha256=identity['sha256'],fixtureSha256=hashlib.sha256(fixture.read_bytes()).hexdigest(),generatedRuntimeVerified=True,capturedBoundStopVerified=True,allLifetimeLeasesReleased=True,selectionAuthorized=False,productionAdmission=False)))
finally:
 if passed:shutil.rmtree(root)
 else:print('Retained controlled execution fixture',root,file=sys.stderr)
