// Valid reference-normalized metadata + supplied observations, never native reader proof.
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
let passed=false,compared=0,cliComparisons=0,sample;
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
  framesHash.update(JSON.stringify(frame)+'\n');const actual=run(frame);assert.equal(actual.status,0,actual.stderr);const wrapper=JSON.parse(actual.stdout);
  assert.equal(wrapper.projectionOnly,true);assert.deepEqual(wrapper.report,expected,JSON.stringify(c));
  const args=[cli,'release','verify-manifest',manifestPath,'--assets-root',assetsRoot,'--json'];
  if(c.release!==undefined)args.push('--release-version',c.release);
  const previous=spawnSync(process.execPath,args,{env:{PATH:'',HOME:root,USERPROFILE:root},cwd:root,encoding:'utf8',timeout:30000,maxBuffer:4*1024*1024});
  assert(!previous.error);assert.equal(previous.signal,null);assert.equal(previous.status,expected.ok?0:1,previous.stderr);
  const {action,...report}=JSON.parse(previous.stdout);assert.equal(action,'verify-manifest');assert.deepEqual(report,expected);cliComparisons++;
  assert.deepEqual(await snapshot(root),before);compared++;
  if(sample===undefined)sample=structuredClone(frame);
 }
 let negative=0;
 const variants=[];
 for(const change of [{manifestPath:'relative/service.json'},{extra:'closed'}])variants.push({...structuredClone(sample),...change});
 let f=structuredClone(sample);f.observations[0].assetName='swapped.bin';variants.push(f);
 f=structuredClone(sample);f.observations.push(structuredClone(f.observations[0]));variants.push(f);
 f=structuredClone(sample);f.observations=[];variants.push(f);
 f=structuredClone(sample);f.manifest.artifact.platforms=[];variants.push(f);
 f=structuredClone(sample);f.manifest.artifact.platforms.push(structuredClone(f.manifest.artifact.platforms[0]));f.observations.push({...structuredClone(f.observations[0]),platform:'other'});variants.push(f);
 f=structuredClone(sample);f.observations[0].exists=false;variants.push(f);
 f=structuredClone(sample);f.manifest.version='x'.repeat(4097);variants.push(f);
 f=structuredClone(sample);f.manifest.artifact.platforms[0].assetName=null;f.manifest.artifact.platforms[0].assetUrl='https://example.invalid/';f.manifest.artifact.platforms[0].sha256='x'.repeat(4097);f.observations[0].assetName=null;f.observations[0].exists=false;f.observations[0].actualSha256=null;variants.push(f);
 const boundaryPlatforms=[],boundaryObservations=[];
 for(let i=0;i<32;i++){
  const name='\u0001'.repeat(3627),checksum='\u0002'.repeat(3627+(i===0?52:0)),platform='platform'+i;
  boundaryPlatforms.push({platform,archiveType:'zip',assetName:name,assetUrl:null,sha256:null,checksumValue:null,checksumAssetName:checksum});
  boundaryObservations.push({platform,assetName:name,exists:false,actualSha256:null,checksumFiles:[]});
 }
 variants.push({manifestPath:process.platform==='win32'?'C:\\tmp\\service.json':'/tmp/service.json',assetsRoot:process.platform==='win32'?'C:\\tmp\\assets':'/tmp/assets',releaseVersion:null,serviceJsonExists:true,
  manifest:{id:'generated',version:'1',artifact:{sourceRepo:'owner/repo',tag:'2026.12.27-abcdef0',platforms:boundaryPlatforms}},observations:boundaryObservations});
 for(const frame of variants){const actual=run(frame);assert.notEqual(actual.status,0);assert.equal(actual.stdout,'');negative++;}
 for(const [name,path]of Object.entries({native,reference,cli,normalizer}))assert.equal(hash(await readFile(path)),pins[name]);
 for(const p of sourceFiles)assert.equal(hash((await readFile(join(referenceRoot,p),'utf8')).replaceAll('\r\n','\n')),sourcePins[p]);
 assert.equal(git('rev-parse','HEAD'),sourceRevision);assert.equal(git('status','--porcelain'),'');
 passed=true;console.log(JSON.stringify({classification:'pure-valid-manifest-supplied-report',sourceRevision,compared,cliComparisons,negative,pins,sourcePins,canonicalTextPinNormalization:'CRLF-to-LF',nodeVersion:process.version,suppliedFramesSha256:framesHash.digest('hex'),projectionOnly:true,generatedStateUnchanged:true,referenceNormalizationPreparation:true,nativeManifestReader:false,nativeAssetReader:false,nativeCommandExitMapping:false,releaseAuthority:false,installedRouting:false}));
}finally{if(passed)await rm(root,{recursive:true});else console.error('Retained controlled release report fixture',root);}
