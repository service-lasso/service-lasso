// Pure native observations compared with the unchanged real generated-file verifier.
import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {readFile,writeFile,mkdtemp,rm,readdir,lstat} from 'node:fs/promises';
import {resolve,join,dirname} from 'node:path';
import {tmpdir} from 'node:os';
import {spawnSync} from 'node:child_process';
import {pathToFileURL} from 'node:url';
assert.equal(process.argv.length,5);
const [native,reference,catalog]=process.argv.slice(2).map(p=>resolve(p));
const {verifyReleaseManifest}=await import(pathToFileURL(reference));
const hash=b=>createHash('sha256').update(b).digest('hex');
const referenceRoot=resolve(dirname(reference),'../../..');
const sourceFiles=['src/runtime/release/manifest-verification.ts','src/runtime/discovery/validateManifest.ts'];
const sourcePins=Object.fromEntries(await Promise.all(sourceFiles.map(async p=>[p,hash((await readFile(join(referenceRoot,p),'utf8')).replaceAll('\r\n','\n'))])));
const pins={native:hash(await readFile(native)),reference:hash(await readFile(reference)),referenceLock:hash((await readFile(join(referenceRoot,'package-lock.json'),'utf8')).replaceAll('\r\n','\n'))};
const sourceRoot=resolve(import.meta.dirname,'../..');
const git=(...args)=>{const p=spawnSync('git',args,{cwd:sourceRoot,encoding:'utf8'});assert.equal(p.status,0);return p.stdout.trim();};
const sourceRevision=git('rev-parse','HEAD');assert.equal(git('status','--porcelain'),'');
const base=JSON.parse(await readFile(join(catalog,'@node/service.json'),'utf8'));
const payload=Buffer.from('generated per-asset observation\n'),digest=hash(payload),other='e'.repeat(64);
const good=`${digest} payload.bin\n`,wrong=`${other} payload.bin\n`;
const cases=[
 {sha:digest},{sha:digest.toUpperCase()},{value:digest},{sha:other},{sha:digest,exists:false},
 {},{exists:false},
 {named:'named.txt',files:{'named.txt':good}},
 {named:'named.txt',files:{'SHA256SUMS.txt':good}},
 {named:'named.txt',files:{'named.txt':'','SHA256SUMS.txt':good}},
 {named:'named.txt',files:{'named.txt':wrong}},
 {files:{'SHA256SUMS.txt':good,'SHA256SUMS':wrong}},
 {files:{'SHA256SUMS.txt':'not a checksum','SHA256SUMS':good}},
 {files:{'SHA256SUMS':good}},{files:{'SHA256SUMS.txt':wrong}},
 {files:{'SHA256SUMS.txt':`${other} payload.bin\n${digest} payload.bin`}},
 {sha:digest,files:{'SHA256SUMS.txt':wrong}},
 {asset:' payload.bin ',sha:digest},{platform:'darwin-arm64',sha:digest},
 {platform:'win32-x64',archive:'zip',sha:digest},
 {named:'SHA256SUMS.txt',files:{'SHA256SUMS':good}},
 {named:'named.txt',exists:false,files:{'named.txt':good}},
 {files:{'SHA256SUMS.txt':`${digest}\u0085payload.bin`}},
 {files:{'SHA256SUMS.txt':`${digest}\ufeffpayload.bin`}},
];
const root=await mkdtemp(join(tmpdir(),'native-release-assets-'));
async function snapshot(){return await Promise.all((await readdir(root)).sort().map(async name=>{
 const path=join(root,name),m=await lstat(path);assert(m.isFile()&&!m.isSymbolicLink());
 return [name,m.dev,m.ino,m.mode,m.size,m.mtimeMs,m.ctimeMs,hash(await readFile(path))];
}));}
let passed=false,count=0;
try{
 for(const c of cases){
  for(const name of await readdir(root))await rm(join(root,name));
  const manifest=structuredClone(base),platform=c.platform??'linux-x64',exists=c.exists??true;
  manifest.artifact.platforms={[platform]:{assetName:c.asset??'payload.bin',archiveType:c.archive??'tar.gz',command:'./node'}};
  const p=manifest.artifact.platforms[platform];
  if(c.sha)p.sha256=c.sha;
  if(c.value)p.checksum={algorithm:'sha256',value:c.value};
  if(c.named)p.checksum={algorithm:'sha256',assetName:c.named};
  await writeFile(join(root,'service.json'),JSON.stringify(manifest));
  if(exists)await writeFile(join(root,'payload.bin'),payload);
  for(const [name,content]of Object.entries(c.files??{}))await writeFile(join(root,name),content);
  const before=await snapshot();
  const expected=await verifyReleaseManifest({manifestPath:join(root,'service.json')});
  assert(!expected.findings.some(f=>f.code==='invalid-service-manifest'),JSON.stringify(expected));
  assert.equal(expected.assets.length,1);
  const observation={platform,assetName:p.assetName,archiveType:p.archiveType,sha256:p.sha256??null,
   checksumValue:p.checksum?.value??null,checksumAssetName:p.checksum?.assetName??null,exists,
   actualSha256:exists?digest:null,checksumFiles:Object.entries(c.files??{}).map(([name,content])=>({name,content}))};
  const actual=spawnSync(native,[],{input:JSON.stringify(observation),env:{PATH:''},encoding:'utf8',timeout:10000,maxBuffer:4*1024*1024});
  assert(!actual.error);assert.equal(actual.signal,null);assert.equal(actual.status,0,actual.stderr);
  assert.deepEqual(JSON.parse(actual.stdout),{asset:expected.assets[0],findings:expected.findings.filter(f=>f.platform===platform)},JSON.stringify(c));
  assert.deepEqual(await snapshot(),before);count++;
 }
 assert.equal(hash(await readFile(native)),pins.native);assert.equal(hash(await readFile(reference)),pins.reference);
 const basic={platform:'linux-x64',assetName:'payload.bin',archiveType:'zip',sha256:null,checksumValue:null,checksumAssetName:null,exists:false,actualSha256:null,checksumFiles:[]};
 let negative=0;
 for(const change of [
  {assetName:''},{assetName:'x'.repeat(4097)},{archiveType:'unknown'},{exists:true},
  {exists:true,actualSha256:'invalid'},{platform:'x'.repeat(257)},{assetUrl:'https://example.invalid/payload'},
  {checksumFiles:[{name:'same',content:''},{name:'same',content:''}]},
  {checksumFiles:Array.from({length:9},(_,n)=>({name:String(n),content:''}))},
 ]){
  const p=spawnSync(native,[],{input:JSON.stringify({...basic,...change}),env:{PATH:''},encoding:'utf8',timeout:10000,maxBuffer:1024*1024});
  assert(!p.error);assert.equal(p.signal,null);assert.notEqual(p.status,0);assert.equal(p.stdout,'');negative++;
 }
 for(const p of sourceFiles)assert.equal(hash((await readFile(join(referenceRoot,p),'utf8')).replaceAll('\r\n','\n')),sourcePins[p]);
 assert.equal(git('rev-parse','HEAD'),sourceRevision);assert.equal(git('status','--porcelain'),'');
 passed=true;console.log(JSON.stringify({classification:'pure-supplied-asset-report',sourceRevision,cases:count,negative,pins,sourcePins,canonicalTextPinNormalization:'CRLF-to-LF',nodeVersion:process.version,generatedStateUnchanged:true,nativeAssetReader:false,urlNaming:false,fullReport:false,releaseAuthority:false,installedRouting:false}));
}finally{if(passed)await rm(root,{recursive:true});else console.error('Retained controlled release asset fixture',root);}
