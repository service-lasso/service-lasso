"""Generated bundle qualification through the product archive; never enrolls trust."""
import argparse,json,shutil,subprocess,sys,tempfile,time
from pathlib import Path
import build as packaging
from qualify import verify
ROOT=packaging.ROOT

def run(a):
 if packaging.observed()!=a.expected_target:raise ValueError('matching_native_host_required')
 packaging.clean(a.qualification_source_revision)
 held=verify(a.directory,a.version,a.source_revision,a.expected_target,a.archive_sha256)
 provenance=json.loads(held['core-provenance.json'][0])
 if provenance.get('artifactCustody')!={'protocol':1,'required':True}:raise ValueError('required_lifetime_protocol_missing')
 triple,host=packaging.TARGETS[a.expected_target]
 if provenance['triple']!=triple or provenance['host']!=host:raise ValueError('native_host_identity_mismatch')
 evidence=a.evidence.absolute()
 for parent in [evidence,*evidence.parents]:
  if parent.is_symlink():raise ValueError('redirected_evidence_root')
 evidence.mkdir(mode=0o700)
 candidate=json.loads((a.directory/'candidate.json').read_text());archive=(a.directory/candidate['archive']).resolve(strict=True)
 now=int(time.time());release={'schemaVersion':1,'product':'service-lasso-core-bundle','repository':'service-lasso/service-lasso','channel':'generated-qualification','sequence':a.sequence,'version':a.version,'sourceCommit':a.source_revision,'host':host,'target':a.expected_target,'triple':triple,'issued':now-1,'expires':now+3600,'archiveName':archive.name,'url':f'https://github.com/service-lasso/service-lasso/releases/download/{a.version}/{archive.name}','size':archive.stat().st_size,'sha256':a.archive_sha256,'componentManifestSha256':candidate['componentManifestSha256'],'files':{name:{'size':len(raw),'sha256':packaging.digest(raw),'executable':not name.endswith('.json')}for name,(raw,_)in sorted(held.items())}}
 identity=evidence/'generated-release.json';identity.write_text(json.dumps(release));identity.chmod(0o600)
 suffix='.exe'if a.expected_target.startswith('win32-')else''
 fixtures={name:(a.fixture_bin/(name+suffix)).resolve(strict=True)for name in ['bundle_qualification','bundle_stage_fixture','artifact_guard_fixture']}
 pins={name:packaging.digest(path.read_bytes())for name,path in fixtures.items()}
 scripts=ROOT/'rust/updater/tests';common=[str(a.source_revision),str(a.version)]
 commands={
 'archive':[sys.executable,'-B',scripts/'bundle_archive.py',fixtures['bundle_qualification'],archive,identity,*common],
 'staging':[sys.executable,'-B',scripts/'bundle_staging.py',fixtures['bundle_stage_fixture'],archive,identity,*common],
 'materialization':[sys.executable,'-B',scripts/'bundle_materialization.py',fixtures['bundle_stage_fixture'],identity,archive,*common],
 'canonical':[sys.executable,'-B',scripts/'bundle_materialized_execution.py',fixtures['bundle_stage_fixture'],fixtures['artifact_guard_fixture'],identity,archive,*common],
 }
 payload=Path(tempfile.mkdtemp(prefix='native-bundle-proof-payload-',dir=Path.home()));payload.chmod(0o700)
 for name,(raw,mode)in held.items():file=payload/name;file.write_bytes(raw);file.chmod(mode)
 commands['lifetime']=[sys.executable,'-B',ROOT/'rust/api/tests/artifact_native.py',payload,fixtures['artifact_guard_fixture'],'--required']
 receipts={}
 try:
  for name,command in commands.items():
   with (evidence/(name+'.log')).open('xb')as log:subprocess.run(command,cwd=ROOT,stdout=log,stderr=subprocess.STDOUT,check=True,timeout=600)
   receipts[name]=packaging.digest((evidence/(name+'.log')).read_bytes())
 except BaseException:
  (evidence/'retained-payload.json').write_text(json.dumps({'classification':'generated-failed-qualification-retained','directory':str(payload)}));raise
 else:shutil.rmtree(payload)
 if pins!={name:packaging.digest(path.read_bytes())for name,path in fixtures.items()}or packaging.digest(archive.read_bytes())!=a.archive_sha256:raise ValueError('qualification_input_changed')
 packaging.clean(a.qualification_source_revision)
 result={'classification':'generated-product-native-bundle-qualification','productionAdmission':False,'selectionAuthorized':False,'qualificationSourceRevision':a.qualification_source_revision,'sourceRevision':a.source_revision,'version':a.version,'target':a.expected_target,'archiveSha256':a.archive_sha256,'fixtureDigests':pins,'receiptDigests':receipts}
 (evidence/'qualification.json').write_text(json.dumps(result));return result
if __name__=='__main__':
 p=argparse.ArgumentParser();p.add_argument('--directory',required=True,type=Path);p.add_argument('--evidence',required=True,type=Path);p.add_argument('--fixture-bin',required=True,type=Path);p.add_argument('--expected-target',required=True,choices=packaging.TARGETS);p.add_argument('--source-revision',required=True);p.add_argument('--qualification-source-revision',required=True);p.add_argument('--version',required=True);p.add_argument('--archive-sha256',required=True);p.add_argument('--sequence',type=int,default=1);a=p.parse_args()
 if not __debug__ or a.sequence<1:raise SystemExit('assertions and positive sequence required')
 print(json.dumps(run(a)))
