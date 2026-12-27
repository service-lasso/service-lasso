// Generated private Linux asset observations; manifest normalization remains reference preparation.
import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {createReadStream} from 'node:fs';
import {readFile,writeFile,mkdtemp,mkdir,rm,readdir,lstat,realpath,chmod,link,symlink,readlink,open} from 'node:fs/promises';
import {resolve,dirname,join} from 'node:path';
import {tmpdir} from 'node:os';
import {spawnSync} from 'node:child_process';
import {pathToFileURL} from 'node:url';
assert(['linux','darwin'].includes(process.platform));assert.equal(process.argv.length,6);
const [native,reference,cli,catalog]=process.argv.slice(2).map(p=>resolve(p));
const {verifyReleaseManifest}=await import(pathToFileURL(reference));
const normalizer=resolve(dirname(reference),'../discovery/validateManifest.js');
const {validateServiceManifest}=await import(pathToFileURL(normalizer));
const hash=b=>createHash('sha256').update(b).digest('hex');
const referenceRoot=resolve(dirname(reference),'../../..');
const sourceFiles=['src/cli.ts','src/runtime/release/manifest-verification.ts','src/runtime/discovery/validateManifest.ts'];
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
const root=await realpath(await mkdtemp(join(tmpdir(),'native-release-observations-')));
const cases=[{},{sha:other},{exists:false},{checksum:'none'},{checksum:'none',exists:false},
 {checksum:'named',files:{'named.txt':good}},{checksum:'named',files:{'SHA256SUMS.txt':good}},
 {checksum:'named',files:{'named.txt':'not a checksum','SHA256SUMS.txt':good}},
 {checksum:'fallback',files:{'SHA256SUMS.txt':good}},{checksum:'fallback',files:{'SHA256SUMS.txt':'','SHA256SUMS':good}},
 {checksum:'fallback',files:{'SHA256SUMS.txt':`${other} payload.bin`,'SHA256SUMS':good}},
 {checksum:'value'},{serviceJson:false},{version:null},{tag:null},{release:'invalid'},
 {release:'2025.1.1-1234567'},{release:'\ufeff2026.12.27-abcdef0\ufeff'},{release:'\u00852026.12.27-abcdef0\u0085'},
 {platforms:['win32-x64','linux-x64']},{url:'https://example.invalid/dir/payload.bin'},
 {url:'https://example.invalid/'},{artifact:false},{unused:'fifo'},{unused:'symlink'},{serviceJsonText:'not the source manifest'}];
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
 await mkdir(assetsRoot,{mode:0o700});await file(join(assetsRoot,marker),'generated-release-observations-v1\n');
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
 const bytes=JSON.stringify(manifest);await file(manifestPath,bytes);
 if(c.serviceJson!==false)await file(join(assetsRoot,'service.json'),c.serviceJsonText??bytes);
 if(c.exists!==false)await file(join(assetsRoot,'payload.bin'),payload);
 for(const [name,content]of Object.entries(c.files??{}))await file(join(assetsRoot,name),content);
 if(c.unused==='fifo')fifo(join(assetsRoot,'SHA256SUMS.txt'));
 if(c.unused==='symlink')await symlink('../source.json',join(assetsRoot,'SHA256SUMS.txt'));
 const admitted=validateServiceManifest(manifest,manifestPath),artifact=admitted.artifact;
 const platforms=Object.entries(artifact?.platforms??{}).map(([platform,p])=>({platform,archiveType:p.archiveType,assetName:p.assetName??null,assetUrl:p.assetUrl??null,sha256:p.sha256??null,checksumValue:p.checksum?.value??null,checksumAssetName:p.checksum?.assetName??null}));
 const request={manifestPath,assetsRoot,releaseVersion:c.release??null,manifest:{id:admitted.id,version:admitted.version??null,artifact:artifact?{sourceRepo:artifact.source.repo,tag:artifact.source.tag??null,platforms}:null}};
 return {directory,assetsRoot,manifestPath,request};
}
function run(request){const p=spawnSync(native,[],{input:JSON.stringify(request),env:{PATH:''},encoding:'utf8',timeout:10000,maxBuffer:4*1024*1024});assert.ifError(p.error);assert.equal(p.signal,null);return p;}
let passed=false,compared=0,cliComparisons=0,qualificationRefusals=0,nativeSafety=0,nativeOnly=0;
try{
 for(const c of cases){
  const f=await prepare(c),before=await snapshot(f.directory);
  const expected=await verifyReleaseManifest({manifestPath:f.manifestPath,assetsRoot:f.assetsRoot,releaseVersion:c.release});
  assert(!expected.findings.some(row=>row.code==='invalid-service-manifest'));
  requestsHash.update(JSON.stringify(f.request)+'\n');const actual=run(f.request);assert.equal(actual.status,0,actual.stderr);const wrapper=JSON.parse(actual.stdout);
  assert.equal(wrapper.projectionOnly,true);assert.equal(wrapper.generatedFileObservations,true);assert.equal(wrapper.nativeManifestReader,false);assert.equal(wrapper.releaseAuthority,false);
  assert.deepEqual(wrapper.report,expected,JSON.stringify(c));
  const args=[cli,'release','verify-manifest',f.manifestPath,'--assets-root',f.assetsRoot,'--json'];if(c.release!==undefined)args.push('--release-version',c.release);
  const prev=spawnSync(process.execPath,args,{env:{PATH:'',HOME:f.directory,USERPROFILE:f.directory},cwd:f.directory,encoding:'utf8',timeout:30000,maxBuffer:4*1024*1024});
  assert.ifError(prev.error);assert.equal(prev.signal,null);assert.equal(prev.status,expected.ok?0:1,prev.stderr);
  const {action,...report}=JSON.parse(prev.stdout);assert.equal(action,'verify-manifest');assert.deepEqual(report,expected);cliComparisons++;
  assert.deepEqual(await snapshot(f.directory),before);compared++;
 }
 const negatives=[
  ['qualification','missing-marker',async f=>rm(join(f.assetsRoot,marker))],
  ['qualification','bad-marker',async f=>file(join(f.assetsRoot,marker),'wrong')],
  ['qualification','root-mode',async f=>chmod(f.assetsRoot,0o755)],
  ['qualification','marker-alias',async f=>{await file(join(f.directory,'marker'),'generated-release-observations-v1\n');await rm(join(f.assetsRoot,marker));await symlink('../marker',join(f.assetsRoot,marker));}],
  ['safety','file-mode',async f=>chmod(join(f.assetsRoot,'payload.bin'),0o644)],
  ['safety','hardlink',async f=>link(join(f.assetsRoot,'payload.bin'),join(f.assetsRoot,'extra-link'))],
  ['safety','file-alias',async f=>{await file(join(f.directory,'target'),payload);await rm(join(f.assetsRoot,'payload.bin'));await symlink('../target',join(f.assetsRoot,'payload.bin'));}],
  ['safety','nested-name',async f=>{await mkdir(join(f.assetsRoot,'sub'),{mode:0o700});await file(join(f.assetsRoot,'sub/payload.bin'),payload);for(const p of f.request.manifest.artifact.platforms)p.assetName='sub/payload.bin';}],
  ['safety','root-alias',async f=>{const alias=join(f.directory,'alias');await symlink('assets',alias);f.request.assetsRoot=alias;f.assetsRoot=alias;}],
  ['safety','checksum-utf8',async f=>{for(const p of f.request.manifest.artifact.platforms){p.sha256=null;p.checksumAssetName='named.txt';}await file(join(f.assetsRoot,'named.txt'),Buffer.concat([Buffer.from([255]),Buffer.from('\n'+good)]));}],
  ['safety','checksum-quota',async f=>{for(const p of f.request.manifest.artifact.platforms){p.sha256=null;p.checksumAssetName='named.txt';}await file(join(f.assetsRoot,'named.txt'),'#'+'x'.repeat(4*1024*1024)+'\n'+good);}],
  ['safety','checksum-frame-quota',async f=>{for(const p of f.request.manifest.artifact.platforms){p.sha256=null;p.checksumAssetName='named.txt';}await file(join(f.assetsRoot,'named.txt'),'#'+'x'.repeat(2*1024*1024)+'\n'+good);},{platforms:['linux-x64','win32-x64']}],
  ['only','selected-fifo',async f=>{await rm(join(f.assetsRoot,'payload.bin'));fifo(join(f.assetsRoot,'payload.bin'));}],
  ['only','selected-directory',async f=>{await rm(join(f.assetsRoot,'payload.bin'));await mkdir(join(f.assetsRoot,'payload.bin'),{mode:0o700});}],
  ['only','asset-quota',async f=>{const h=await open(join(f.assetsRoot,'payload.bin'),'r+');try{await h.truncate(128*1024*1024+1);}finally{await h.close();}}],
 ];
 for(const [kind,label,change,setup]of negatives){
  const f=await prepare(setup??{});await change(f);
  // Keep the canonical source manifest synchronized with supplied metadata for
  // changed declared-name/checksum cases; no caller observation facts are sent.
  if(['nested-name','checksum-utf8','checksum-quota','checksum-frame-quota'].includes(label)){
   const raw=JSON.parse(await readFile(f.manifestPath,'utf8'));
   for(const p of Object.values(raw.artifact.platforms)){if(label==='nested-name')p.assetName='sub/payload.bin';else{delete p.sha256;p.checksum={algorithm:'sha256',assetName:'named.txt'};}}
   await file(f.manifestPath,JSON.stringify(raw));
  }
  const before=await snapshot(f.directory);
  if(kind!=='only'){const previous=await verifyReleaseManifest({manifestPath:f.manifestPath,assetsRoot:f.assetsRoot});assert.equal(previous.ok,true,label);}
  const actual=run(f.request);assert.notEqual(actual.status,0,label);assert.equal(actual.stdout,'',label);
  assert.deepEqual(await snapshot(f.directory),before,label);
  if(kind==='qualification')qualificationRefusals++;else if(kind==='safety')nativeSafety++;else nativeOnly++;
 }
 const f=await prepare({}),before=await snapshot(f.directory);const closed=run({...f.request,observations:[]});assert.notEqual(closed.status,0);assert.equal(closed.stdout,'');assert.deepEqual(await snapshot(f.directory),before);
 for(const [name,path]of Object.entries({native,reference,cli,normalizer}))assert.equal(hash(await readFile(path)),pins[name]);
 for(const p of sourceFiles)assert.equal(hash((await readFile(join(referenceRoot,p),'utf8')).replaceAll('\r\n','\n')),sourcePins[p]);
 assert.equal(git('rev-parse','HEAD'),sourceRevision);assert.equal(git('status','--porcelain'),'');
 passed=true;console.log(JSON.stringify({classification:'generated-unix-held-release-observations',sourceRevision,compared,cliComparisons,qualificationRefusals,nativeSafety,nativeOnly,closedRefusals:1,pins,sourcePins,canonicalTextPinNormalization:'CRLF-to-LF',nodeVersion:process.version,host:{platform:process.platform,arch:process.arch},metadataRequestsSha256:requestsHash.digest('hex'),generatedStateUnchanged:true,projectionOnly:true,referenceNormalizationPreparation:true,nativeManifestReader:false,productionReader:false,releaseAuthority:false,installedRouting:false,remaining:['Windows/macOS asset reading','native manifest validation','native CLI argv/text/exit','production trust and routing']}));
}finally{if(passed)await rm(root,{recursive:true});else console.error('Retained controlled release observation fixture',root);}
