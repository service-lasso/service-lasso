// Actual verifier + explicit reference-normalization preparation; no native reader.
import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {readFile,writeFile,mkdtemp,rm,lstat,readdir} from 'node:fs/promises';
import {resolve,join,dirname} from 'node:path';
import {tmpdir} from 'node:os';
import {spawnSync} from 'node:child_process';
import {pathToFileURL} from 'node:url';
assert.equal(process.argv.length,5);
const [native,reference,catalog]=process.argv.slice(2).map(p=>resolve(p));
const {verifyReleaseManifest}=await import(pathToFileURL(reference));
const normalizer=resolve(dirname(reference),'../discovery/validateManifest.js');
const {validateServiceManifest}=await import(pathToFileURL(normalizer));
const hash=b=>createHash('sha256').update(b).digest('hex');
const referenceRoot=resolve(dirname(reference),'../../..');
const sourceFiles=['src/runtime/release/manifest-verification.ts','src/runtime/discovery/validateManifest.ts'];
const sourcePins=Object.fromEntries(await Promise.all(sourceFiles.map(async p=>[p,hash((await readFile(join(referenceRoot,p),'utf8')).replaceAll('\r\n','\n'))])));
const pins={native:hash(await readFile(native)),reference:hash(await readFile(reference)),normalizer:hash(await readFile(normalizer)),referenceLock:hash((await readFile(join(referenceRoot,'package-lock.json'),'utf8')).replaceAll('\r\n','\n'))};
const sourceRoot=resolve(import.meta.dirname,'../..');
const git=(...args)=>{const p=spawnSync('git',args,{cwd:sourceRoot,encoding:'utf8'});assert.equal(p.status,0);return p.stdout.trim();};
const sourceRevision=git('rev-parse','HEAD');assert.equal(git('status','--porcelain'),'');
const lock=await readFile(join(sourceRoot,'rust/core/Cargo.lock'),'utf8');
const urlVersion=/name = "url"\r?\nversion = "([^"]+)"/.exec(lock)?.[1];assert(urlVersion);
const root=await mkdtemp(join(tmpdir(),'native-release-names-'));
const manifestPath=join(root,'service.json');
const base=JSON.parse(await readFile(join(catalog,'@node/service.json'),'utf8'));
const cases=[
 {location:'https://example.invalid/dir/payload.zip'},
 {location:'https://fixture:fixture-only@example.invalid/payload.zip?private=fixture#fragment'},
 {location:'https://example.invalid/dir/payload%20x.zip'},
 {location:'https://example.invalid/a/../payload.zip'},
 {location:'https://example.invalid/%2e%2e/payload.zip'},
 {location:'https://example.invalid/dir/'},{location:'https://example.invalid/'},
 {location:'file:///tmp/payload.zip'},{location:'mailto:payload.zip'},
 {location:'data:text/plain,payload.zip'},{location:'relative/dir/payload.zip'},
 {location:'//example.invalid/path/payload.zip'},
 {location:'https://exa mple.invalid/path/payload.zip'},
 {location:' payload.zip '},{location:'\ufeffhttps://example.invalid/payload.zip\ufeff'},
 {location:'\u0085https://example.invalid/payload.zip\u0085'},
 {location:'https://example.invalid/pay\nload.zip'},
 {location:'https:\\example.invalid\\payload.zip'},
 {location:'C:\\folder\\payload.zip'},
 {location:'https://example.invalid/%F0%9F%98%80.zip'},
 {location:'https://example.invalid/é.zip'},
 {name:'chosen.zip',location:'https://example.invalid/other.zip'},
 {name:' \ufeffchosen.zip\ufeff ',location:'https://example.invalid/other.zip'},
 {name:' ',location:'https://example.invalid/payload.zip'},
 {name:'literal?query#fragment.zip'}, {name:'plain.zip'}, {},
];
async function snapshot(){return await Promise.all((await readdir(root)).sort().map(async name=>{
 const file=join(root,name),m=await lstat(file);assert(m.isFile()&&!m.isSymbolicLink());return [name,m.dev,m.ino,m.mode,m.size,m.mtimeMs,m.ctimeMs,hash(await readFile(file))];
}));}
function nativeResult(input){return spawnSync(native,[],{input:JSON.stringify(input),env:{PATH:''},encoding:'utf8',timeout:10000,maxBuffer:1024*1024});}
let passed=false,compared=0,referenceRefused=0,safety=0;
try{
 for(const c of cases){
  const manifest=structuredClone(base),platform={archiveType:'zip',command:'./node'};
  if(c.name!==undefined)platform.assetName=c.name;if(c.location!==undefined)platform.assetUrl=c.location;
  manifest.artifact.platforms={'linux-x64':platform};await writeFile(manifestPath,JSON.stringify(manifest));
  const before=await snapshot();const expected=await verifyReleaseManifest({manifestPath});
  if(expected.findings.some(f=>f.code==='invalid-service-manifest')){
   assert.throws(()=>validateServiceManifest(manifest,manifestPath));referenceRefused++;assert.deepEqual(await snapshot(),before);continue;
  }
  const admitted=validateServiceManifest(manifest,manifestPath).artifact.platforms['linux-x64'];
  const input={name:admitted.assetName??null,location:admitted.assetUrl??null};
  const actual=nativeResult(input);assert(!actual.error);assert.equal(actual.signal,null);assert.equal(actual.status,0,actual.stderr);
  assert.equal(JSON.parse(actual.stdout),expected.assets[0].assetName,JSON.stringify(c));
  assert.deepEqual(await snapshot(),before);compared++;
 }
 for(const c of [{name:'x'.repeat(4097)},{location:'https://example.invalid/'+ 'é'.repeat(1500)}]){
  const manifest=structuredClone(base);manifest.artifact.platforms={'linux-x64':{archiveType:'zip',command:'./node',...(c.name?{assetName:c.name}:{assetUrl:c.location})}};
  await writeFile(manifestPath,JSON.stringify(manifest));const before=await snapshot();const expected=await verifyReleaseManifest({manifestPath});
  assert(!expected.findings.some(f=>f.code==='invalid-service-manifest'));assert(expected.assets[0].assetName.length>4096);
  const normalized=validateServiceManifest(manifest,manifestPath).artifact.platforms['linux-x64'];
  const actual=nativeResult({name:normalized.assetName??null,location:normalized.assetUrl??null});
  assert(!actual.error);assert.equal(actual.signal,null);assert.notEqual(actual.status,0);assert.equal(actual.stdout,'');
  assert.deepEqual(await snapshot(),before);safety++;
 }
 const malformed=nativeResult({name:'plain.zip',extra:'closed'});assert.notEqual(malformed.status,0);assert.equal(malformed.stdout,'');
 assert.equal(hash(await readFile(native)),pins.native);assert.equal(hash(await readFile(reference)),pins.reference);assert.equal(hash(await readFile(normalizer)),pins.normalizer);
 for(const p of sourceFiles)assert.equal(hash((await readFile(join(referenceRoot,p),'utf8')).replaceAll('\r\n','\n')),sourcePins[p]);
 assert.equal(git('rev-parse','HEAD'),sourceRevision);assert.equal(git('status','--porcelain'),'');
 passed=true;console.log(JSON.stringify({classification:'pure-release-name-projection',sourceRevision,compared,referenceRefused,sourcePins,canonicalTextPinNormalization:'CRLF-to-LF',nodeVersion:process.version,urlParser:{crate:'url',version:urlVersion},nativeSafety:safety,closedRefusals:1,pins,generatedStateUnchanged:true,referenceNormalizationPreparation:true,nativeManifestReader:false,nativeAssetReader:false,fullReport:false,urlTransport:false,releaseAuthority:false,installedRouting:false}));
}finally{if(passed)await rm(root,{recursive:true});else console.error('Retained controlled release name fixture',root);}
