// Actual canonical reference/discovery preparation; native discovery is not admitted.
import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {readFile, readdir, lstat, mkdtemp, rm} from 'node:fs/promises';
import {resolve, dirname, join} from 'node:path';
import {tmpdir} from 'node:os';
import {pathToFileURL, fileURLToPath} from 'node:url';
import {spawnSync} from 'node:child_process';
assert.equal(process.argv.length,5,'native fixture, reference CLI and source catalog required');
const [native, cli, catalog]=process.argv.slice(2).map(p=>resolve(p));
const digest=bytes=>createHash('sha256').update(bytes).digest('hex');
const sourceRoot=fileURLToPath(new URL('../..',import.meta.url));
const git=(...args)=>{const p=spawnSync('git',args,{cwd:sourceRoot,encoding:'utf8'});assert.equal(p.status,0);return p.stdout.trim();};
const source=git('rev-parse','HEAD');assert.equal(git('status','--porcelain'),'');
const nativeHash=digest(await readFile(native)),cliHash=digest(await readFile(cli));
async function manifests() {
 const rows=[];
 for(const entry of await readdir(catalog,{withFileTypes:true})) {
  if(!entry.isDirectory() || entry.name==='.service-lasso-removed') continue;
  const path=join(catalog,entry.name,'service.json'), meta=await lstat(path);
  assert(meta.isFile() && !meta.isSymbolicLink());
  rows.push([entry.name,meta.dev,meta.ino,meta.mode,meta.size,digest(await readFile(path))]);
 }
 return rows.sort((a,b)=>a[0].localeCompare(b[0]));
}
const before=await manifests();
const discovery=resolve(dirname(cli),'runtime/discovery/discoverServices.js');
const discoveryHash=digest(await readFile(discovery));
const {discoverServices}=await import(pathToFileURL(discovery));
const discovered=await discoverServices(catalog);
const snapshot=discovered.map(row=>row.manifest);
const request={currentCoreRoot:catalog,targetServicesRoot:catalog,currentServices:snapshot,targetServices:snapshot};
const root=await mkdtemp(join(tmpdir(),'native-template-reference-'));
let passed=false;
try {
 const previous=spawnSync(process.execPath,[cli,'template','check-upgrade',catalog,'--core-services-root',catalog,'--json'],{
  cwd:root,env:{PATH:'',HOME:root,USERPROFILE:root},encoding:'utf8',timeout:30000,maxBuffer:4*1024*1024});
 assert.equal(previous.status,0,previous.stderr);
 const {action,...expected}=JSON.parse(previous.stdout);assert.equal(action,'check-upgrade');
 const actual=spawnSync(native,[],{input:JSON.stringify(request),env:{PATH:''},encoding:'utf8',timeout:10000,maxBuffer:4*1024*1024});
 assert.equal(actual.status,0,actual.stderr);
 assert.equal(actual.stdout,JSON.stringify(expected)+'\n');
 assert.deepStrictEqual(await manifests(),before);
 assert.deepStrictEqual(await readdir(root),[],'canonical read created workspace/config state');
 assert.equal(digest(await readFile(native)),nativeHash);assert.equal(digest(await readFile(cli)),cliHash);
 assert.equal(digest(await readFile(discovery)),discoveryHash);
 assert.equal(git('rev-parse','HEAD'),source);assert.equal(git('status','--porcelain'),'');
 passed=true;
 console.log(JSON.stringify({classification:'actual-reference-inventory-projection-preparation',sourceRevision:source,
  nativeSha256:nativeHash,referenceCliSha256:cliHash,referenceDiscoverySha256:discoveryHash,
  snapshotSha256:digest(JSON.stringify(request)),services:discovered.length,providers:expected.checkedProviders,
  canonicalReferenceObserved:true,catalogStateUnchanged:true,nativeDiscoveryAdmitted:false,nativeLauncherAdmitted:false}));
} finally {
 if(passed) await rm(root,{recursive:true});
 else console.error('Retained controlled template reference fixture',root);
}
