// Generated Linux actual process argv/stdout/exit; never installed release authority.
import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {createReadStream} from 'node:fs';
import {readFile,writeFile,mkdtemp,mkdir,rm,readdir,lstat,realpath,chmod,link,symlink,readlink,open} from 'node:fs/promises';
import {resolve,dirname,join} from 'node:path';
import {tmpdir} from 'node:os';
import {spawnSync} from 'node:child_process';
import {pathToFileURL} from 'node:url';
assert(['linux','darwin'].includes(process.platform));
const launcher=process.argv[6]==='--launcher';assert.equal(process.argv.length,launcher?7:6);
const unavailable=launcher?'native command unavailable\n':'generated release verification unavailable\n';
const [native,reference,cli,catalog]=process.argv.slice(2,6).map(p=>resolve(p));
const {verifyReleaseManifest}=await import(pathToFileURL(reference));
const normalizer=resolve(dirname(reference),'../discovery/validateManifest.js');
const hash=b=>createHash('sha256').update(b).digest('hex');
const referenceRoot=resolve(dirname(reference),'../../..');
const sourceFiles=['src/runtime/cli/release.ts','src/cli.ts','src/runtime/release/manifest-verification.ts','src/runtime/discovery/validateManifest.ts'];
const sourcePins=Object.fromEntries(await Promise.all(sourceFiles.map(async p=>[p,hash((await readFile(join(referenceRoot,p),'utf8')).replaceAll('\r\n','\n'))])));
const pins={native:hash(await readFile(native)),reference:hash(await readFile(reference)),cli:hash(await readFile(cli)),normalizer:hash(await readFile(normalizer)),referenceLock:hash((await readFile(join(referenceRoot,'package-lock.json'),'utf8')).replaceAll('\r\n','\n'))};
const sourceRoot=resolve(import.meta.dirname,'../..');
const git=(...args)=>{const p=spawnSync('git',args,{cwd:sourceRoot,encoding:'utf8'});assert.equal(p.status,0);return p.stdout.trim();};
const sourceRevision=git('rev-parse','HEAD');assert.equal(git('status','--porcelain'),'');
const requestsHash=createHash('sha256');
const base=JSON.parse(await readFile(join(catalog,'@node/service.json'),'utf8'));
base.artifact.source.tag='2026.12.27-abcdef0';delete base.artifact.source.channel;
const payload=Buffer.from('generated held asset observation\n'),digest=hash(payload),other='e'.repeat(64),good=`${digest} payload.bin\n`;
const marker='RELEASE-OBSERVATION-QUALIFICATION';
const root=await realpath(await mkdtemp(join(tmpdir(),'native-release-process-')));
const cases=[{},{sha:other},{exists:false},{checksum:'none'},{checksum:'none',exists:false},
 {checksum:'named',files:{'named.txt':good}},{checksum:'named',files:{'SHA256SUMS.txt':good}},
 {checksum:'named',files:{'named.txt':'not a checksum','SHA256SUMS.txt':good}},
 {checksum:'fallback',files:{'SHA256SUMS.txt':good}},{checksum:'fallback',files:{'SHA256SUMS.txt':'','SHA256SUMS':good}},
 {checksum:'fallback',files:{'SHA256SUMS.txt':`${other} payload.bin`,'SHA256SUMS':good}},
 {checksum:'value'},{serviceJson:false},{version:null},{tag:null},{release:'invalid'},
 {release:'2025.1.1-1234567'},{release:'\ufeff2026.12.27-abcdef0\ufeff'},{release:'\u00852026.12.27-abcdef0\u0085'},
 {platforms:['win32-x64','linux-x64']},{url:'https://example.invalid/dir/payload.bin'},
 {url:'https://example.invalid/'},{artifact:false},{unused:'fifo'},{unused:'symlink'},{serviceJsonText:'not the source manifest'},{normalized:true}];
async function file(path,bytes){await writeFile(path,bytes,{mode:0o600});}
async function snapshot(path){return await Promise.all((await readdir(path)).sort().map(async name=>{
 const p=join(path,name),m=await lstat(p);let body;
 if(m.isSymbolicLink())body=['symlink',await readlink(p)];
 else if(m.isDirectory())body=['directory',await snapshot(p)];
 else if(m.isFile()){const h=createHash('sha256');for await(const bytes of createReadStream(p))h.update(bytes);body=['regular',h.digest('hex')];}
 else body=[m.isFIFO()?'fifo':'other'];
 return [name,m.dev,m.ino,m.nlink,m.mode,m.size,m.mtimeMs,m.ctimeMs,body];
}));}
function fifo(path){const p=spawnSync('/usr/bin/mkfifo',['-m','600',path],{env:{PATH:''},encoding:'utf8',timeout:3000});assert.ifError(p.error);assert.equal(p.status,0,p.stderr);}
async function prepare(c){
 const directory=await mkdtemp(join(root,'case-')),assetsRoot=join(directory,'assets'),manifestPath=join(directory,'source.json');
 await mkdir(assetsRoot,{mode:0o700});await file(join(assetsRoot,marker),'generated-release-observations-v1\n');await file(join(directory,marker),'generated-release-observations-v1\n');
 const manifest=structuredClone(base);if(c.version===null)delete manifest.version;
 if(c.tag===null){delete manifest.artifact.source.tag;manifest.artifact.source.channel='latest';}
 manifest.artifact.platforms={};
 for(const platform of c.platforms??['linux-x64']){
  const p={archiveType:'zip',command:'./node'};if(c.url)p.assetUrl=c.url;else p.assetName=c.asset??'payload.bin';
  if(!c.checksum)p.sha256=c.sha??digest;else if(c.checksum==='value')p.checksum={algorithm:'sha256',value:digest};
  else if(c.checksum==='named')p.checksum={algorithm:'sha256',assetName:'named.txt'};
  manifest.artifact.platforms[platform]=p;
 }
 if(c.artifact===false)delete manifest.artifact;
 if(c.normalized){
  manifest.id=' '+manifest.id+' ';manifest.name='\ufeff'+manifest.name+' ';manifest.description=' '+manifest.description+' ';
  if(manifest.version)manifest.version='\ufeff'+manifest.version+' ';
  manifest.artifact.source.repo=' '+manifest.artifact.source.repo+' ';manifest.artifact.source.tag=' '+manifest.artifact.source.tag+' ';
 }
 const bytes=JSON.stringify(manifest);await file(manifestPath,bytes);
 if(c.serviceJson!==false)await file(join(assetsRoot,'service.json'),c.serviceJsonText??bytes);
 if(c.exists!==false)await file(join(assetsRoot,'payload.bin'),payload);
 for(const [name,content]of Object.entries(c.files??{}))await file(join(assetsRoot,name),content);
 if(c.unused==='fifo')fifo(join(assetsRoot,'SHA256SUMS.txt'));
 if(c.unused==='symlink')await symlink('../source.json',join(assetsRoot,'SHA256SUMS.txt'));
 const argv=['release','verify-manifest',manifestPath,'--assets-root',assetsRoot];
 if(c.release!==undefined)argv.push('--release-version',c.release);
 const request={argv};
 return {directory,assetsRoot,manifestPath,request};
}
function run(request){const p=spawnSync(native,request.argv,{env:{PATH:''},encoding:'utf8',timeout:15000,maxBuffer:4*1024*1024});assert.ifError(p.error);assert.equal(p.signal,null);return p;}
let passed=false,compared=0,cliComparisons=0;
try{
 for(const c of cases){
  const f=await prepare(c),before=await snapshot(f.directory);
  const expected=await verifyReleaseManifest({manifestPath:f.manifestPath,assetsRoot:f.assetsRoot,releaseVersion:c.release});
  assert(!expected.findings.some(row=>row.code==='invalid-service-manifest'));
  for(const json of [false,true]){
   const request={argv:[...f.request.argv,...(json?['--json']:[])]};requestsHash.update(JSON.stringify(request)+'\n');
   const actual=run(request);
   const previous=spawnSync(process.execPath,[cli,...request.argv],{env:{PATH:'',HOME:f.directory,USERPROFILE:f.directory},cwd:f.directory,encoding:'utf8',timeout:30000,maxBuffer:4*1024*1024});
   assert.ifError(previous.error);assert.equal(previous.signal,null);assert.equal(previous.status,expected.ok?0:1,previous.stderr);
   assert.equal(actual.status,previous.status,actual.stderr);assert.equal(actual.stderr,'');assert.equal(actual.stdout,previous.stdout,JSON.stringify(c));cliComparisons++;
  }
  assert.deepEqual(await snapshot(f.directory),before);compared++;
 }
 let defaultRootComparisons=0;
 {
  const f=await prepare({}),before=await snapshot(f.directory);
  for(const json of [false,true]){
   const request={argv:['release','verify-manifest',f.manifestPath,...(json?['--json']:[])]};requestsHash.update(JSON.stringify(request)+'\n');
   const actual=run(request);
   const previous=spawnSync(process.execPath,[cli,...request.argv],{env:{PATH:'',HOME:f.directory,USERPROFILE:f.directory},cwd:f.directory,encoding:'utf8',timeout:30000,maxBuffer:4*1024*1024});
   assert.ifError(previous.error);assert.equal(previous.signal,null);assert.equal(actual.status,previous.status,actual.stderr);assert.equal(actual.stderr,'');assert.equal(actual.stdout,previous.stdout);defaultRootComparisons++;
  }
  assert.deepEqual(await snapshot(f.directory),before);
 }
 const checks=[
  ['qualification','source-marker',async f=>rm(join(f.directory,marker))],
  ['qualification','asset-marker',async f=>rm(join(f.assetsRoot,marker))],
  ['qualification','source-mode',async f=>chmod(f.directory,0o755)],
  ['qualification','asset-mode',async f=>chmod(f.assetsRoot,0o755)],
  ['safety','source-hardlink',async f=>link(f.manifestPath,join(f.directory,'linked-source'))],
  ['safety','source-symlink',async f=>{await file(join(f.directory,'target'),await readFile(f.manifestPath));await rm(f.manifestPath);await symlink('target',f.manifestPath);}],
  ['safety','asset-hardlink',async f=>link(join(f.assetsRoot,'payload.bin'),join(f.assetsRoot,'linked-asset'))],
  ['safety','asset-mode',async f=>chmod(join(f.assetsRoot,'payload.bin'),0o644)],
  ['safety','duplicate-key',async f=>{const text=await readFile(f.manifestPath,'utf8');await file(f.manifestPath,'{"id":"duplicate",'+text.slice(1));}],
  ['invalid','invalid-json',async f=>file(f.manifestPath,'{')],
  ['invalid','invalid-declaration',async f=>{const m=JSON.parse(await readFile(f.manifestPath,'utf8'));m.name=123;await file(f.manifestPath,JSON.stringify(m));}],
  ['only','source-fifo',async f=>{await rm(f.manifestPath);fifo(f.manifestPath);}],
  ['only','source-directory',async f=>{await rm(f.manifestPath);await mkdir(f.manifestPath,{mode:0o700});}],
  ['only','source-utf8',async f=>file(f.manifestPath,Buffer.from([255]))],
  ['only','source-quota',async f=>file(f.manifestPath,' '.repeat(4*1024*1024+1))],
  ['only','asset-fifo',async f=>{await rm(join(f.assetsRoot,'payload.bin'));fifo(join(f.assetsRoot,'payload.bin'));}],
 ];
 const counts={qualification:0,safety:0,invalid:0,only:0};
 for(const [kind,label,change]of checks){
  const f=await prepare({});await change(f);const before=await snapshot(f.directory);
  if(kind==='safety'||kind==='qualification'){const previous=await verifyReleaseManifest({manifestPath:f.manifestPath,assetsRoot:f.assetsRoot});assert.equal(previous.ok,true,label);}
  if(kind==='invalid'){const previous=await verifyReleaseManifest({manifestPath:f.manifestPath,assetsRoot:f.assetsRoot});assert(previous.findings.some(x=>x.code==='invalid-service-manifest'),label);}
  const actual=run(f.request);assert.equal(actual.status,2,label);assert.equal(actual.stdout,'',label);assert.equal(actual.stderr,unavailable,label);
  assert.deepEqual(await snapshot(f.directory),before,label);counts[kind]++;
 }
 let nested=0;for(let i=0;i<33;i++)nested=[nested];
 const minimal={id:'svc',name:'Service',description:'Bounded native refusal'};
 const rawLimits=[
  ['duplicate keys','{"id":"svc","name":"Service","description":"Bounded","version":"first","version":"last"}'],
  ['unpaired surrogate',String.raw`{"id":"svc","name":"\ud800","description":"Bounded"}`],
  ['overflowing ignored number','{"id":"svc","name":"Service","description":"Bounded","ignored":1e999}'],
  ['object quota',JSON.stringify({...minimal,...Object.fromEntries(Array.from({length:257},(_,i)=>['extra'+i,i]))})],
  ['array quota',JSON.stringify({...minimal,ignored:Array(4097).fill(0)})],
  ['depth quota',JSON.stringify({...minimal,ignored:nested})],
  ['string quota',JSON.stringify({...minimal,ignored:'x'.repeat(1024*1024+1)})],
  ['byte quota',JSON.stringify({...minimal,ignored:'x'.repeat(4*1024*1024)})],
  ...[
   ['pattern byte quota',{VALUE:'a'.repeat(4097)}],['group quota',{VALUE:'(a)'.repeat(129)}],
   ['nesting quota',{VALUE:'('.repeat(65)+'a'+')'.repeat(65)}],
   ['alternative quota',{VALUE:Array(130).fill('a').join('|')}],
   ['declaration quota',Object.fromEntries(Array.from({length:33},(_,i)=>['V'+i,'a']))],
   ['total pattern quota',Object.fromEntries(Array.from({length:32},(_,i)=>['V'+i,'a'.repeat(1025)]))],
  ].map(([name,outputvarregex])=>[name,JSON.stringify({...minimal,outputvarregex})]),
 ];
 for(const [label,raw]of rawLimits){
  const f=await prepare({artifact:false});await file(f.manifestPath,raw);const before=await snapshot(f.directory);
  const previous=await verifyReleaseManifest({manifestPath:f.manifestPath,assetsRoot:f.assetsRoot});
  assert(!previous.findings.some(row=>row.code==='invalid-service-manifest'),label);
  const actual=run(f.request);assert.equal(actual.status,2,label);assert.equal(actual.stdout,'',label);assert.equal(actual.stderr,unavailable,label);
  assert.deepEqual(await snapshot(f.directory),before,label);
 }
 const f=await prepare({}),before=await snapshot(f.directory);
 const badArgv=[[],['release'],['release','other',f.manifestPath],['release','verify-manifest'],['release','verify-manifest','--json'],[...f.request.argv,'--unknown'],[...f.request.argv,'--assets-root'],[...f.request.argv,'extra'],[...f.request.argv,'--assets-root',''],[...f.request.argv,'--json=true'],[...f.request.argv,'--'],[...f.request.argv,...Array(65).fill('--json')],[...f.request.argv,'x'.repeat(4097)],['release','verify-manifest',f.manifestPath,...Array(25).fill(['--services-root','x'.repeat(4096)]).flat()]];
 const rejectedArgv=badArgv.filter(argv=>!launcher||argv.length);
 for(const argv of rejectedArgv){const result=run({argv});assert.equal(result.status,2);assert.equal(result.stdout,'');assert.equal(result.stderr,unavailable);}
 const python=`import os,subprocess,json,sys
native=sys.argv[1];argv=json.loads(sys.argv[2]);mode=sys.argv[3];launcher=sys.argv[4]=='launcher'
if mode=='invalid-utf8':
 p=subprocess.run([os.fsencode(native),*([b'release'] if launcher else []),bytes([255])],stdout=subprocess.PIPE,stderr=subprocess.PIPE,env={'PATH':''},timeout=15)
 out=p.stdout.decode()
else:
 r,w=os.pipe();os.close(r)
 try:p=subprocess.run([native,*argv],stdout=w,stderr=subprocess.PIPE,env={'PATH':''},timeout=15)
 finally:os.close(w)
 out=''
print(json.dumps({'exit':p.returncode,'stdout':out,'stderr':p.stderr.decode()}))`;
 for(const mode of ['broken-output','invalid-utf8']){
  const helper=spawnSync('/usr/bin/python3',['-B','-c',python,native,JSON.stringify(f.request.argv),mode,launcher?'launcher':'example'],{env:{PATH:''},encoding:'utf8',timeout:30000,maxBuffer:65536});
  assert.ifError(helper.error);assert.equal(helper.signal,null);assert.equal(helper.status,0,helper.stderr);
  assert.deepEqual(JSON.parse(helper.stdout),{exit:2,stdout:'',stderr:unavailable});
 }
 const relative={argv:['release','verify-manifest','source.json','--assets-root',f.assetsRoot,'--json']};
 const previousRelative=spawnSync(process.execPath,[cli,...relative.argv],{env:{PATH:'',HOME:f.directory,USERPROFILE:f.directory},cwd:f.directory,encoding:'utf8',timeout:30000,maxBuffer:4*1024*1024});
 assert.ifError(previousRelative.error);assert.equal(previousRelative.signal,null);assert.equal(JSON.parse(previousRelative.stdout).action,'verify-manifest');
 const nativeRelative=run(relative);assert.equal(nativeRelative.status,2);assert.equal(nativeRelative.stdout,'');assert.equal(nativeRelative.stderr,unavailable);
 assert.deepEqual(await snapshot(f.directory),before);
 for(const [name,path]of Object.entries({native,reference,cli,normalizer}))assert.equal(hash(await readFile(path)),pins[name]);
 for(const p of sourceFiles)assert.equal(hash((await readFile(join(referenceRoot,p),'utf8')).replaceAll('\r\n','\n')),sourcePins[p]);
 assert.equal(git('rev-parse','HEAD'),sourceRevision);assert.equal(git('status','--porcelain'),'');
 passed=true;console.log(JSON.stringify({classification:'generated-unix-actual-release-process',sourceRevision,compared,cliComparisons,defaultRootComparisons,refusals:counts,normalizerSafetyRefusals:rawLimits.length,argvRefusals:rejectedArgv.length,brokenOutputRefused:true,invalidUtf8ArgvRefused:true,nativePathSafetyDifferences:1,actualNativeProcessExit:true,pins,sourcePins,nodeVersion:process.version,host:{platform:process.platform,arch:process.arch},requestsSha256:requestsHash.digest('hex'),generatedStateUnchanged:true,generatedOnly:true,referenceNormalizationPreparation:false,generatedRawManifestReader:true,productionReader:false,releaseAuthority:false,canonicalLauncherRouting:launcher,installedRouting:false,remaining:['known normalizer safety refusals','Windows/macOS reader','invalid-manifest structured output','full CLI global grammar','installed routing and release authority']}));
}finally{if(passed)await rm(root,{recursive:true});else console.error('Retained controlled release process fixture',root);}
