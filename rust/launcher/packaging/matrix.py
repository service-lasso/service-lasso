"""Native launcher matrix identity and complete current-run evidence."""
import argparse,json,re,subprocess
from pathlib import Path
from build import observed,native
from qualify import verify,decode

TOOLCHAIN='1.99.0'
CASES=['start-foreground','authenticated-already-running','observer-start-and-restart-no-mutation','invalid-env-overflow-fixed-zero-restart-preserves-owner','live-service-before-restart','bad-profile-restart-preserves-live-demo','confirmed-restart-new-instance-stops-demo','durable-autostart-disabled-preserved','confirmed-stop','single-stdout-document-including-actual-policy-recovery','valid-restart-occupied-fixed-destination-stopped-checkpoint','fixed-occupied-start-refusal-stable-checkpoint','explicit-port-overrides-invalid-env','staging-clean']
TEARDOWN=['stdin-eof-owned-exit','signal-owned-exit','confirmed-command-stop']
HOSTS={'linux-x64':('ubuntu-latest','x86_64-unknown-linux-gnu',''),'linux-arm64':('ubuntu-24.04-arm','aarch64-unknown-linux-gnu',''),'win32-x64':('windows-latest','x86_64-pc-windows-msvc','.exe'),'win32-arm64':('windows-11-arm','aarch64-pc-windows-msvc','.exe')}

def validate_receipts(rows,revision,run,attempt):
 if not re.fullmatch(r'[0-9a-f]{40}',revision) or len(rows)!=4 or {r.get('target') for r in rows}!=set(HOSTS):raise ValueError('incomplete_matrix')
 for r in rows:
  target=r['target']; runner,triple,suffix=HOSTS[target]; c=r['candidate']; q=r['qualification']; l=r['lifecycle']; pin=c['sha256']; version='0.1.0-dev.'+revision[:7]
  if (r['runner'],r['triple'],r['suffix'],r['observed'],r['compilerHost'],r['compilerVersion'],r['revision'],r['run'],r['attempt'])!=(runner,triple,suffix,target,triple,TOOLCHAIN,revision,run,attempt):raise ValueError('host_identity')
  if c.get('classification')!='generated-core-distribution-qualification' or c.get('productionAdmission') is not False or type(c.get('schemaVersion')) is not int or c['schemaVersion']!=1 or not re.fullmatch(r'[0-9a-f]{64}',pin) or (c['sourceRevision'],c['target'],c['version'],c['archive'])!=(revision,target,version,f'service-lasso-{version}-{target}.tar.gz'):raise ValueError('candidate_identity')
  if (q['sourceRevision'],q['target'],q['archiveSha256'])!=(revision,target,pin) or any(q.get(k) is not True for k in ('actualGateway','actualCustodianService','emptyPath')):raise ValueError('qualification_failed')
  if q.get('classification')!='generated-native-core-distribution-qualification' or q.get('productionAdmission') is not False or q.get('teardown')!=TEARDOWN or q.get('componentStagingCleanAfter')!=['normal','early-error','signal'] or type(q.get('tamperedComponentRefusals')) is not int or q['tamperedComponentRefusals']!=3:raise ValueError('qualification_cases')
  if l.get('actualCases')!=CASES or l.get('fixtureDisposition')!='removed-after-proof':raise ValueError('lifecycle_cases')
  if type(l.get('policyRecoveryStreamChecked')) is not bool or (l['sourceRevision'],l['target'],l['archiveSha256'],l['status'],l['policyRecoveryStreamChecked'])!=(revision,target,pin,'PASS',target.startswith('linux-')):raise ValueError('lifecycle_failed')

def read(path):
 from qualify import decode
 return decode(path.read_bytes())

def preflight(target,runner,triple,suffix,revision):
 if HOSTS.get(target)!=(runner,triple,suffix) or observed()!=target:raise ValueError('native_host_required')
 compiler=subprocess.check_output(['rustc','-vV'],text=True).splitlines()
 if 'host: '+triple not in compiler or 'release: '+TOOLCHAIN not in compiler or subprocess.check_output(['git','rev-parse','HEAD'],text=True).strip()!=revision:raise ValueError('native_compiler_required')

def host(target,runner,triple,suffix,revision,run,attempt,directory):
 preflight(target,runner,triple,suffix,revision)
 return dict(target=target,runner=runner,triple=triple,suffix=suffix,observed=observed(),compilerHost=triple,compilerVersion=TOOLCHAIN,revision=revision,run=run,attempt=attempt,candidate=read(directory/'candidate.json'),qualification=read(directory/'qualification.json'),lifecycle=read(directory/'lifecycle.json'))

def aggregate(directory,revision,run,attempt):
 dirs=list(directory.iterdir())
 if {p.name for p in dirs}!={f'core-launcher-{t}' for t in HOSTS} or len(dirs)!=4:raise ValueError('artifact_set')
 rows=[]
 for path in dirs:
  row=read(path/'receipt.json'); rows.append(row); c=row['candidate']
  if path.name!='core-launcher-'+row['target']:raise ValueError('artifact_identity')
 validate_receipts(rows,revision,run,attempt)
 for path,row in zip(dirs,rows):
  if any(json.dumps(read(path/(name+'.json')),sort_keys=True,allow_nan=False)!=json.dumps(row[name],sort_keys=True,allow_nan=False) for name in ('candidate','qualification','lifecycle')):raise ValueError('standalone_receipt_mismatch')
  c=row['candidate']; held=verify(path,c['version'],revision,row['target'],c['sha256'])
  provenance=decode(held['core-provenance.json'][0]); manifest=decode(held['core-components.json'][0]); target=row['target']; triple=HOSTS[target][1]
  host_name={'linux-x64':'linux-x86_64','linux-arm64':'linux-aarch64','win32-x64':'windows-x86_64','win32-arm64':'windows-aarch64'}[target]
  if provenance.get('triple')!=triple or provenance.get('host')!=host_name or manifest.get('host')!=host_name:raise ValueError('archive_host_identity')
  for name,(raw,_) in held.items():
   if not name.endswith('.json'):native(raw,row['target'])
 return {'status':'PASS','sourceRevision':revision,'run':run,'attempt':attempt,'targets':sorted(HOSTS)}

if __name__=='__main__':
 p=argparse.ArgumentParser();p.add_argument('mode',choices=['preflight','host','aggregate']);p.add_argument('--directory',type=Path,required=True);p.add_argument('--revision',required=True);p.add_argument('--run',required=True);p.add_argument('--attempt',required=True);p.add_argument('--target');p.add_argument('--runner');p.add_argument('--triple');p.add_argument('--suffix',default='');a=p.parse_args()
 result=preflight(a.target,a.runner,a.triple,a.suffix,a.revision) if a.mode=='preflight' else host(a.target,a.runner,a.triple,a.suffix,a.revision,a.run,a.attempt,a.directory) if a.mode=='host' else aggregate(a.directory,a.revision,a.run,a.attempt)
 print(json.dumps(result,sort_keys=True))
