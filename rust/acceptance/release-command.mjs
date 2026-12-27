// Dormant argv/render projection over supplied facts; actual CLI differential only.
import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {readFile,writeFile,mkdtemp,mkdir,rm,readdir,lstat} from 'node:fs/promises';
import {resolve,dirname,join} from 'node:path';
import {tmpdir} from 'node:os';
import {spawnSync} from 'node:child_process';
import {pathToFileURL} from 'node:url';
assert.equal(process.argv.length,6);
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
const framesHash=createHash('sha256');
const base=JSON.parse(await readFile(join(catalog,'@node/service.json'),'utf8'));
base.artifact.source.tag='2026.12.27-abcdef0';delete base.artifact.source.channel;
const payload=Buffer.from('generated complete report projection\n'),digest=hash(payload),other='e'.repeat(64),good=`${digest} payload.bin\n`;
const cases=[
 {},{sha:other},{exists:false},{checksum:'none'},{checksum:'none',exists:false},
 {checksum:'named',files:{'named.txt':good}},{checksum:'named',files:{'SHA256SUMS.txt':good}},
 {checksum:'named',files:{'named.txt':'not a checksum','SHA256SUMS.txt':good}},
 {checksum:'fallback',files:{'SHA256SUMS.txt':good}},
 {checksum:'fallback',files:{'SHA256SUMS.txt':'','SHA256SUMS':good}},
 {checksum:'fallback',files:{'SHA256SUMS.txt':`${other} payload.bin`,'SHA256SUMS':good}},
 {checksum:'value'},{serviceJson:false},{version:null},{tag:null},{release:'invalid'},
 {release:'2025.1.1-1234567'},{release:'\ufeff2026.12.27-abcdef0\ufeff'},
 {release:'\u00852026.12.27-abcdef0\u0085'},
 {platforms:['win32-x64','linux-x64']},{url:'https://example.invalid/dir/payload.bin'},
 {url:'https://example.invalid/'},{artifact:false},
];
const root=await mkdtemp(join(tmpdir(),'native-release-report-'));
const manifestDirectory=join(root,'manifest'),assetsRoot=join(root,'assets');await mkdir(manifestDirectory);await mkdir(assetsRoot);
const manifestPath=join(manifestDirectory,'service.json');
async function snapshot(path){return await Promise.all((await readdir(path)).sort().map(async name=>{
 const file=join(path,name),m=await lstat(file);assert(!m.isSymbolicLink());return [name,m.dev,m.ino,m.mode,m.size,m.mtimeMs,m.ctimeMs,m.isDirectory()?await snapshot(file):hash(await readFile(file))];
}));}
function run(frame){const p=spawnSync(native,[],{input:JSON.stringify(frame),env:{PATH:''},encoding:'utf8',timeout:10000,maxBuffer:4*1024*1024});assert(!p.error);assert.equal(p.signal,null);return p;}
let passed=false,compared=0,cliComparisons=0,grammarComparisons=0,sample,lastFrame;
try{
 for(const c of cases){
  for(const name of await readdir(assetsRoot))await rm(join(assetsRoot,name));
  const manifest=structuredClone(base);
  if(c.version===null)delete manifest.version;
  if(c.tag===null){delete manifest.artifact.source.tag;manifest.artifact.source.channel='latest';}
  manifest.artifact.platforms={};
  for(const name of c.platforms??['linux-x64']){
   const p={archiveType:'zip',command:'./node'};
   if(c.url)p.assetUrl=c.url;else p.assetName='payload.bin';
   if(!c.checksum)p.sha256=c.sha??digest;
   else if(c.checksum==='value')p.checksum={algorithm:'sha256',value:digest};
   else if(c.checksum==='named')p.checksum={algorithm:'sha256',assetName:'named.txt'};
   manifest.artifact.platforms[name]=p;
  }
  if(c.artifact===false)delete manifest.artifact;
  const bytes=JSON.stringify(manifest);await writeFile(manifestPath,bytes);
  if(c.serviceJson!==false)await writeFile(join(assetsRoot,'service.json'),bytes);
  if(c.exists!==false)await writeFile(join(assetsRoot,'payload.bin'),payload);
  for(const [name,content] of Object.entries(c.files??{}))await writeFile(join(assetsRoot,name),content);
  const before=await snapshot(root);
  const expected=await verifyReleaseManifest({manifestPath,assetsRoot,releaseVersion:c.release});
  assert(!expected.findings.some(f=>f.code==='invalid-service-manifest'),JSON.stringify(expected));
  const admitted=validateServiceManifest(manifest,manifestPath),artifact=admitted.artifact;
  const platforms=Object.entries(artifact?.platforms??{}).map(([platform,p])=>({platform,archiveType:p.archiveType,assetName:p.assetName??null,assetUrl:p.assetUrl??null,
   sha256:p.sha256??null,checksumValue:p.checksum?.value??null,checksumAssetName:p.checksum?.assetName??null}));
  const observations=expected.assets.map(asset=>({platform:asset.platform,assetName:asset.assetName,exists:asset.status==='present',
   actualSha256:asset.status==='present'?digest:null,checksumFiles:asset.assetName===null?[]:Object.entries(c.files??{}).map(([name,content])=>({name,content}))}));
  const frame={manifestPath,assetsRoot,releaseVersion:c.release??null,serviceJsonExists:c.serviceJson!==false,
   manifest:{id:admitted.id,version:admitted.version??null,artifact:artifact?{sourceRepo:artifact.source.repo,tag:artifact.source.tag??null,platforms}:null},observations};
  const argv=['release','verify-manifest',manifestPath,'--assets-root',assetsRoot];
  if(c.release!==undefined)argv.push('--release-version',c.release);
  lastFrame=structuredClone(frame);
  for(const json of [false,true]){
   const words=[...argv,...(json?['--json']:[])];
   const request={argv:words,frame};framesHash.update(JSON.stringify(request)+'\n');
   const actual=run(request);assert.equal(actual.status,0,actual.stderr);const wrapper=JSON.parse(actual.stdout);
   assert.equal(wrapper.projectionOnly,true);assert.equal(wrapper.nativeManifestReader,false);
   const previous=spawnSync(process.execPath,[cli,...words],{env:{PATH:'',HOME:root,USERPROFILE:root},cwd:root,encoding:'utf8',timeout:30000,maxBuffer:4*1024*1024});
   assert(!previous.error);assert.equal(previous.signal,null);assert.equal(previous.status,expected.ok?0:1,previous.stderr);
   assert.equal(wrapper.rendered.commandExit,previous.status);assert.equal(wrapper.rendered.stdout,previous.stdout,JSON.stringify(c));cliComparisons++;
  }
  assert.deepEqual(await snapshot(root),before);compared++;
  if(sample===undefined)sample=structuredClone(frame);
 }
 const grammarCases=[
  {frame:lastFrame,argv:['release','verify-manifest',manifestPath,'--assets-root','ignored','--assets-root',assetsRoot,'--json','--json']},
  {frame:lastFrame,argv:['release','verify-manifest',manifestPath,'--services-root','--json','--workspace-root','--assets-root','--assets-root',assetsRoot]},
  {frame:{...lastFrame,releaseVersion:'--json'},argv:['release','verify-manifest',manifestPath,'--release-version','ignored','--release-version','--json','--assets-root',assetsRoot]},
  ...[false,true].map(json=>({frame:{...lastFrame,assetsRoot:manifestDirectory,serviceJsonExists:true},argv:['release','verify-manifest',manifestPath,...(json?['--json']:[])]})),
 ];
 for(const request of grammarCases){
  framesHash.update(JSON.stringify(request)+'\n');const actual=run(request);assert.equal(actual.status,0,actual.stderr);
  const previous=spawnSync(process.execPath,[cli,...request.argv],{env:{PATH:'',HOME:root,USERPROFILE:root},cwd:root,encoding:'utf8',timeout:30000,maxBuffer:4*1024*1024});
  assert(!previous.error);assert.equal(previous.signal,null);const wrapper=JSON.parse(actual.stdout);
  assert.equal(wrapper.rendered.stdout,previous.stdout);assert.equal(wrapper.rendered.commandExit,previous.status);grammarComparisons++;
 }
 const beforeNegative=await snapshot(root);
 let negative=0;
 const words=['release','verify-manifest',manifestPath,'--assets-root',assetsRoot];
 const invalid=[[],['release'],['release','other',manifestPath],['release','verify-manifest'],['release','verify-manifest','--json'],[...words,'--unknown'],[...words,'--assets-root'],[...words,'extra'],[...words,'--assets-root',''],[...words,'--release-version','other'],[...words,'--assets-root','elsewhere'],[...words,'--json=true'],[...words,'--'],[...words,...Array(65).fill('--json')],[...words,'x'.repeat(4097)],[...words,'--services-root','bad\u0000value']];
 for(const argv of invalid){const r=run({argv,frame:sample});assert.notEqual(r.status,0);assert.equal(r.stdout,'');negative++;}
 const boundary=structuredClone(sample);boundary.manifest.artifact.platforms=[];boundary.observations=[];
 for(let i=0;i<32;i++){
  const platform='bounded'+i,name='\u0001'.repeat(3500),checksum='\u0002'.repeat(3500);
  boundary.manifest.artifact.platforms.push({platform,archiveType:'zip',assetName:name,assetUrl:null,sha256:null,checksumValue:null,checksumAssetName:checksum});
  boundary.observations.push({platform,assetName:name,exists:false,actualSha256:null,checksumFiles:[]});
 }
 const boundaryResult=run({argv:[...words,'--json'],frame:boundary});assert.notEqual(boundaryResult.status,0);assert.equal(boundaryResult.stdout,'');negative++;
 const relative=['release','verify-manifest','manifest/service.json','--assets-root',assetsRoot,'--json'];
 const previousRelative=spawnSync(process.execPath,[cli,...relative],{env:{PATH:'',HOME:root,USERPROFILE:root},cwd:root,encoding:'utf8',timeout:30000,maxBuffer:4*1024*1024});
 assert(!previousRelative.error);assert.equal(previousRelative.signal,null);assert.equal(JSON.parse(previousRelative.stdout).action,'verify-manifest');
 const nativeRelative=run({argv:relative,frame:lastFrame});assert.notEqual(nativeRelative.status,0);assert.equal(nativeRelative.stdout,'');
 assert.deepEqual(await snapshot(root),beforeNegative);
 passed=true;
 console.log(JSON.stringify({compared,cliComparisons,grammarComparisons,negative,nativePathSafetyDifferences:1,sourceRevision,pins,sourcePins,framesSha256:framesHash.digest('hex'),projectionOnly:true,nativeManifestReader:false,nativeAssetReader:false,installedRouting:false,releaseAuthority:false}));
}finally{if(passed)await rm(root,{recursive:true});else console.error('Retained controlled release command fixture',root);}
