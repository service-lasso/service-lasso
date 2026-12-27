// Actual canonical verifier over generated files; native receives observations only.
import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {readFile,writeFile,mkdtemp,rm,lstat,readdir} from 'node:fs/promises';
import {resolve,dirname,join} from 'node:path';
import {tmpdir} from 'node:os';
import {pathToFileURL} from 'node:url';
import {spawnSync} from 'node:child_process';
assert.equal(process.argv.length,5);
const [native,reference,catalog]=process.argv.slice(2).map(p=>resolve(p));
const {verifyReleaseManifest}=await import(pathToFileURL(reference));
const hash=b=>createHash('sha256').update(b).digest('hex');
const referenceRoot=resolve(dirname(reference),'../../..');
const sourceFiles=['src/runtime/release/manifest-verification.ts','src/runtime/discovery/loadManifest.ts','src/runtime/discovery/validateManifest.ts'];
const sourcePins=Object.fromEntries(await Promise.all(sourceFiles.map(async p=>[p,hash((await readFile(join(referenceRoot,p),'utf8')).replaceAll('\r\n','\n'))])));
const identities={native:hash(await readFile(native)),reference:hash(await readFile(reference)),referenceLock:hash((await readFile(join(referenceRoot,'package-lock.json'),'utf8')).replaceAll('\r\n','\n'))};
const sourceRoot=resolve(import.meta.dirname,'../..');
const git=(...args)=>{const p=spawnSync('git',args,{cwd:sourceRoot,encoding:'utf8'});assert.equal(p.status,0);return p.stdout.trim();};
const sourceRevision=git('rev-parse','HEAD');assert.equal(git('status','--porcelain'),'');
const root=await mkdtemp(join(tmpdir(),'native-release-fragments-'));
const manifestPath=join(root,'service.json'),payload=Buffer.from('generated release verification payload\n');
const digest=hash(payload),other='e'.repeat(64);
const base=JSON.parse(await readFile(join(catalog,'@node/service.json'),'utf8'));
base.artifact.platforms={'linux-x64':{assetName:'payload.bin',archiveType:'tar.gz',command:'./node'}};
base.artifact.source.tag='2026.12.27-abcdef0';delete base.artifact.source.channel;
async function snapshot(){
 const rows=[];for(const name of (await readdir(root)).sort()){
  const path=join(root,name),m=await lstat(path);assert(m.isFile()&&!m.isSymbolicLink());
  rows.push([name,m.dev,m.ino,m.mode,m.size,m.mtimeMs,m.ctimeMs,hash(await readFile(path))]);
 }return rows;
}
const nativeResult=request=>{
 const p=spawnSync(native,[],{input:JSON.stringify(request),env:{PATH:''},encoding:'utf8',timeout:10000,maxBuffer:4*1024*1024});
 assert(!p.error);assert.equal(p.signal,null);assert.equal(p.status,0,p.stderr);return JSON.parse(p.stdout);
};
let passed=false,metadata=0,entries=0,direct=0;
try {
 await writeFile(join(root,'payload.bin'),payload);
 for(const [version,tag,release] of [
  ['v1','2026.12.27-abcdef0',null],['v1','2026.99.99-ABCDEF0',null],
  ['v1','2026.12.27-abcdef0','2026.12.27-abcdef0'],['v1','2026.12.27-abcdef0','2025.1.1-1234567'],
  ['v1','2026.12.27-abcdef0','invalid'],['v1','2026.12.27-abcdef0','\ufeff2026.12.27-abcdef0\ufeff'],
  ['v1','2026.12.27-abcdef0','\u00852026.12.27-abcdef0\u0085'],
  [null,'2026.12.27-abcdef0',null],['v1',null,null],['v1',null,'2026.1.1-abcdef0'],
 ]) {
  const manifest=structuredClone(base);if(version===null)delete manifest.version;else manifest.version=version;
  if(tag===null){delete manifest.artifact.source.tag;manifest.artifact.source.channel='latest';}else manifest.artifact.source.tag=tag;manifest.artifact.platforms['linux-x64'].sha256=digest;
  await writeFile(manifestPath,JSON.stringify(manifest));const before=await snapshot();
  const actual=await verifyReleaseManifest({manifestPath,releaseVersion:release??undefined});
  assert(!actual.findings.some(x=>x.code==='invalid-service-manifest'),JSON.stringify(actual));
  const expected=actual.findings.filter(x=>['missing-runtime-version','missing-release-version','invalid-release-version','release-version-mismatch'].includes(x.code));
  assert.deepEqual(nativeResult({kind:'metadata',version,tag,release}),expected);
  assert.deepEqual(await snapshot(),before);metadata++;
 }
 for(const content of [
  `${digest} payload.bin\n`,`${digest.toUpperCase()} *payload.bin\r\n`,
  `# comment\n${digest} dir/payload.bin\n`,`${digest}\ufeffpayload.bin`,
  `${digest}\u0085payload.bin`,`${other} payload.bin\n${digest} payload.bin`,
  `${digest} other.bin\n${other} payload.bin`,`${digest} sub/payload.bin/`,
  `${digest} x\u2028payload.bin`,`${digest} payload.bin\rwrong`,
  `bad payload.bin\n${digest} payload.bin`,`${digest}payload.bin`, '',
 ]) {
  const manifest=structuredClone(base);manifest.artifact.platforms['linux-x64'].checksum={algorithm:'sha256',assetName:'checksums.txt'};
  await writeFile(manifestPath,JSON.stringify(manifest));await writeFile(join(root,'checksums.txt'),content);const before=await snapshot();
  const actual=await verifyReleaseManifest({manifestPath});
  assert(!actual.findings.some(x=>x.code==='invalid-service-manifest'),JSON.stringify(actual));
  assert.deepEqual(nativeResult({kind:'entry',content,asset:'payload.bin'}),actual.assets[0].checksum.expectedSha256);
  assert.deepEqual(await snapshot(),before);entries++;
 }
 for(const style of ['sha256','checksum']) {
  const manifest=structuredClone(base),platform=manifest.artifact.platforms['linux-x64'];
  if(style==='sha256')platform.sha256=digest.toUpperCase();else platform.checksum={algorithm:'sha256',value:digest};
  await writeFile(manifestPath,JSON.stringify(manifest));const before=await snapshot();
  const actual=await verifyReleaseManifest({manifestPath});
  assert(!actual.findings.some(x=>x.code==='invalid-service-manifest'),JSON.stringify(actual));
  const expected=[actual.assets[0].checksum.expectedSha256,actual.assets[0].checksum.source];
  assert.deepEqual(nativeResult({kind:'direct',value:platform.checksum?.value??null,sha256:platform.sha256??null}),expected);
  assert.deepEqual(await snapshot(),before);direct++;
 }
 assert.equal(hash(await readFile(native)),identities.native);assert.equal(hash(await readFile(reference)),identities.reference);
 let negative=0;
 for(const request of [{kind:'unknown'},{kind:'metadata',extra:'not-reflected'},{kind:'entry',content:'x'.repeat(4*1024*1024+1),asset:'payload.bin'},{kind:'metadata',version:'x'.repeat(4097)}]) {
  const p=spawnSync(native,[],{input:JSON.stringify(request),env:{PATH:''},encoding:'utf8',timeout:10000,maxBuffer:1024*1024});
  assert(!p.error);assert.equal(p.signal,null);assert.notEqual(p.status,0);assert.equal(p.stdout,'');negative++;
 }
 for(const p of sourceFiles)assert.equal(hash((await readFile(join(referenceRoot,p),'utf8')).replaceAll('\r\n','\n')),sourcePins[p]);
 assert.equal(git('rev-parse','HEAD'),sourceRevision);assert.equal(git('status','--porcelain'),'');
 passed=true;console.log(JSON.stringify({classification:'pure-release-report-fragments',sourceRevision,identities,sourcePins,canonicalTextPinNormalization:'CRLF-to-LF',nodeVersion:process.version,metadata,entries,direct,negative,generatedStateUnchanged:true,nativeReader:false,releaseAuthority:false,installedRouting:false}));
}finally{if(passed)await rm(root,{recursive:true});else console.error('Retained controlled release fragment fixture',root);}
