"""Product native Core distribution builder. Source qualification only; never publishes."""
import argparse,gzip,hashlib,io,json,os,platform,re,shutil,subprocess,tarfile
from pathlib import Path
ROOT=Path(__file__).resolve().parents[3]
TARGETS={
'linux-x64':('x86_64-unknown-linux-gnu','linux-x86_64'),'linux-arm64':('aarch64-unknown-linux-gnu','linux-aarch64'),
'win32-x64':('x86_64-pc-windows-msvc','windows-x86_64'),'win32-arm64':('aarch64-pc-windows-msvc','windows-aarch64'),
'darwin-x64':('x86_64-apple-darwin','macos-x86_64'),'darwin-arm64':('aarch64-apple-darwin','macos-aarch64')}
def digest(data):return hashlib.sha256(data).hexdigest()
def encoded(value):return(json.dumps(value,separators=(',',':'),sort_keys=True)+'\n').encode()
def tool(args):return subprocess.check_output(args,cwd=ROOT,text=True).strip()
def observed():
 system={'Linux':'linux','Windows':'win32','Darwin':'darwin'}.get(platform.system())
 machine={'x86_64':'x64','AMD64':'x64','aarch64':'arm64','arm64':'arm64','ARM64':'arm64'}.get(platform.machine())
 return f'{system}-{machine}'
def native(raw,target):
 if len(raw)<64:raise ValueError('truncated_native_image')
 arm=target.endswith('arm64')
 if target.startswith('linux-'):
  valid=raw[:6]==b'\x7fELF\x02\x01'and int.from_bytes(raw[16:18],'little')in[2,3]and int.from_bytes(raw[18:20],'little')==(183 if arm else 62)
 elif target.startswith('darwin-'):
  valid=raw[:4]==b'\xcf\xfa\xed\xfe'and int.from_bytes(raw[4:8],'little')==(0x100000c if arm else 0x1000007)and int.from_bytes(raw[12:16],'little')==2 and int.from_bytes(raw[16:20],'little')>0 and 0<int.from_bytes(raw[20:24],'little')<=len(raw)-32
 else:
  offset=int.from_bytes(raw[60:64],'little');valid=raw[:2]==b'MZ'and 64<=offset<=len(raw)-136
  if valid:
   flags=int.from_bytes(raw[offset+22:offset+24],'little');valid=raw[offset:offset+4]==b'PE\0\0'and int.from_bytes(raw[offset+4:offset+6],'little')==(0xaa64 if arm else 0x8664)and flags&2!=0 and flags&0x2000==0 and int.from_bytes(raw[offset+20:offset+22],'little')>=112 and raw[offset+24:offset+26]==b'\x0b\x02'
 if not valid:raise ValueError('foreign_native_image')
def clean(revision):
 if tool(['git','rev-parse','HEAD'])!=revision or tool(['git','status','--porcelain']):raise ValueError('clean_exact_source_required')
def build(output,target_dir,expected_target,revision,version,installer_qualification=False):
 if observed()!=expected_target:raise ValueError('matching_native_host_required')
 if not re.fullmatch('[0-9a-f]{40}',revision)or not re.fullmatch('[A-Za-z0-9][A-Za-z0-9.+-]{0,127}',version):raise ValueError('invalid_build_identity')
 if installer_qualification and not re.fullmatch('[0-9][A-Za-z0-9.+-]{0,95}',version):raise ValueError('invalid_bundle_version')
 clean(revision)
 output=output.absolute();target_dir=target_dir.absolute()
 if output.exists()or '..'in output.parts or '..'in target_dir.parts or output.is_relative_to(ROOT)or target_dir.is_relative_to(ROOT):raise ValueError('external_fresh_output_required')
 for path in [output,target_dir]:
  for parent in [path,*path.parents]:
   if parent.is_symlink():raise ValueError('redirected_output')
 triple,host=TARGETS[expected_target];suffix='.exe'if expected_target.startswith('win32-')else''
 # Never pass actor/Broker/client credentials into Cargo or build scripts.
 env={k:v for k,v in os.environ.items()if not k.startswith(('SERVICE_LASSO_','LASSO_'))};env['CARGO_INCREMENTAL']='0'
 if installer_qualification:env['SERVICE_LASSO_ARTIFACT_CUSTODY_REQUIRED']='1'
 def cargo(crate,extra=(),additional=None):
  subprocess.run(['cargo','build','--locked','--release','--target',triple,'--target-dir',str(target_dir),'--manifest-path',str(ROOT/'rust'/crate/'Cargo.toml'),*extra],cwd=ROOT,env=dict(env,**(additional or {})),check=True,timeout=1200)
 cargo('process');cargo('api',additional={'SERVICE_LASSO_CANDIDATE_VERSION':version})
 output.mkdir(mode=0o700);payload=output/'payload';payload.mkdir(mode=0o700)
 names=['lasso-gateway','lasso-api','lasso-process-custodian'];components={}
 for name in names:
  raw=(target_dir/triple/'release'/(name+suffix)).read_bytes()
  native(raw,expected_target)
  components[name]=digest(raw);file=payload/(name+suffix);file.write_bytes(raw);file.chmod(0o755)
 manifest={'schemaVersion':1,'version':version,'sourceRevision':revision,'host':host,'components':components}
 raw=encoded(manifest);(payload/'core-components.json').write_bytes(raw)
 cargo('launcher',additional={'SERVICE_LASSO_CANDIDATE_VERSION':version,'SERVICE_LASSO_SOURCE_REVISION':revision,'SERVICE_LASSO_COMPONENT_MANIFEST_SHA256':digest(raw)})
 executable=payload/('service-lasso'+suffix);executable.write_bytes((target_dir/triple/'release'/executable.name).read_bytes());executable.chmod(0o755);native(executable.read_bytes(),expected_target)
 minimal={k:v for k,v in os.environ.items()if k in ['SystemRoot','SYSTEMROOT','TEMP','TMP']};minimal['PATH']=''
 actual=subprocess.check_output([str(executable),'--version'],env=minimal,text=True,timeout=10).strip()
 if actual!=version:raise ValueError('compiled_version_mismatch')
 provenance={'schemaVersion':1,'classification':'source-built-native-core-distribution','productionAdmission':False,'version':version,'sourceRevision':revision,'target':expected_target,'host':host,'triple':triple,'componentManifestSha256':digest(raw),'files':{file.name:digest(file.read_bytes())for file in sorted(payload.iterdir())},'languageRuntimes':[]}
 if installer_qualification:provenance['artifactCustody']={'protocol':1,'required':True}
 (payload/'core-provenance.json').write_bytes(encoded(provenance))
 archive=output/f'service-lasso-{version}-{expected_target}.tar.gz'
 with archive.open('xb')as handle:
  with gzip.GzipFile(filename='',mode='wb',fileobj=handle,mtime=0)as compressed:
   with tarfile.open(fileobj=compressed,mode='w',format=tarfile.USTAR_FORMAT)as tar:
    for file in sorted(payload.iterdir()):
     raw=file.read_bytes();entry=tarfile.TarInfo(file.name);entry.size=len(raw);entry.mode=0o755 if file.name.endswith(suffix)and file.stem in names+['service-lasso']else 0o644;entry.mtime=0;tar.addfile(entry,io.BytesIO(raw))
 result={'schemaVersion':1,'classification':'generated-core-distribution-qualification','productionAdmission':False,'version':version,'sourceRevision':revision,'target':expected_target,'archive':archive.name,'sha256':digest(archive.read_bytes()),'componentManifestSha256':digest((payload/'core-components.json').read_bytes())}
 (output/'candidate.json').write_bytes(encoded(result));(output/'SHA256SUMS.txt').write_bytes(f'{result["sha256"]}  {archive.name}\n'.encode());clean(revision);return result
if __name__=='__main__':
 p=argparse.ArgumentParser();p.add_argument('--output',required=True,type=Path);p.add_argument('--target-dir',required=True,type=Path);p.add_argument('--expected-target',required=True,choices=TARGETS);p.add_argument('--source-revision',required=True);p.add_argument('--version',required=True);p.add_argument('--installer-qualification',action='store_true');a=p.parse_args();print(json.dumps(build(a.output,a.target_dir,a.expected_target,a.source_revision,a.version,a.installer_qualification)))
