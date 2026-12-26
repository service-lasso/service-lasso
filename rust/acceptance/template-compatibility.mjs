// Pure immutable reference comparison; no launcher/adoption claim.
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { resolve, dirname } from 'node:path';
import { pathToFileURL, fileURLToPath } from 'node:url';
import { spawnSync } from 'node:child_process';
const [nativePath, referencePath] = process.argv.slice(2).map(p => resolve(p));
assert(nativePath && referencePath);
const hash = path => createHash('sha256').update(readFileSync(path)).digest('hex');
const nativeHash = hash(nativePath), referenceHash = hash(referencePath);
const referenceRoot=resolve(dirname(referencePath),'../../..');
const canonicalHash=path=>createHash('sha256').update(readFileSync(path,'utf8').replaceAll('\r\n','\n')).digest('hex');
const templateSource=resolve(referenceRoot,'src/runtime/template/upgrade-compatibility.ts');
const comparatorSource=resolve(referenceRoot,'src/runtime/updates/check.ts');
const compilerLock=resolve(referenceRoot,'package-lock.json');
assert.equal(canonicalHash(templateSource),'8140fed8a9b1e67dbede062d5d9a739c6de40e380044938e842c6c553f7cb350','immutable reference source');
assert.equal(canonicalHash(comparatorSource),'8a866c24a0da12323e704cdf8c1e8b0bf38580a18e953a6430ca6f4183261434','immutable comparator source');
assert.equal(canonicalHash(compilerLock),'6ea5923c281245b9ac7f0c07bf87bb766ac1e8a2fadb66457f22d7706fe39b77','locked reference build');
const checkPath=resolve(dirname(referencePath),'../updates/check.js');
const checkHash=hash(checkPath);
// Record exact host-produced JavaScript bytes; source/locked build pins above are portable.
const sourceRoot=fileURLToPath(new URL('../..',import.meta.url));
const git=(...args)=>{const p=spawnSync('git',args,{cwd:sourceRoot,encoding:'utf8'});assert.equal(p.status,0);return p.stdout.trim();};
const source=git('rev-parse','HEAD');assert.equal(git('status','--porcelain'),'');
const { buildTemplateUpgradeCompatibilityReport: reference } = await import(pathToFileURL(referencePath));
const base = { id: '@runtime', name: 'Runtime', role: 'provider', version: '1', artifact: { source: {repo:'owner/runtime', tag:'2026.12.20-abc123'}, platforms:{'linux-x64':{},'win32-x64':{}} }};
const copy = value => structuredClone(value);
const currentRoot = resolve('qualified-template-current'), targetRoot = resolve('qualified-template-target');
const cases = [];
const add = (name,currentServices,targetServices) => cases.push({name, request:{currentCoreRoot:currentRoot,targetServicesRoot:targetRoot,currentServices,targetServices}});
add('empty', [], []);
add('equal', [base], [base]);
add('optional missing', [base], []);
add('required execution provider', [base], [{id:'app',name:'App',execservice:'@runtime'}]);
add('required setup provider', [base], [{id:'app',name:'App',setup:{steps:{prepare:{execservice:'@runtime'}}}}]);
add('unknown execution and setup references', [], [{id:'app',name:'App',execservice:'@missing',setup:{steps:{prepare:{execservice:'@setup-missing'}}}}]);
for (const [name, mutate] of [
 ['role',m=>delete m.role], ['artifact',m=>delete m.artifact],
 ['source',m=>m.artifact.source.repo='other/runtime'],
 ['stale',m=>m.artifact.source.tag='2026.12.19-old'],
 ['newer',m=>m.artifact.source.tag='2026.12.21-new'],
 ['same day different suffix',m=>m.artifact.source.tag='2026.12.20-other'],
 ['unversioned tag',m=>m.artifact.source.tag='v2'],
 ['version',m=>m.version='2'], ['platform',m=>delete m.artifact.platforms['win32-x64']],
 ['channel',m=>{delete m.artifact.source.tag;m.artifact.source.channel='latest';}],
 ['JS BOM trim',m=>m.artifact.source.tag='\uFEFF2026.12.20-abc123\uFEFF'],
 ['JS NEL preservation',m=>m.artifact.source.tag='\u00852026.12.20-abc123\u0085'],
 ['empty version',m=>m.version=''],
]) { const m=copy(base); mutate(m); add(name,[base],[m]); }
for (const [a,b] of [['0000.0.0-a','1900.1.1-b'],['0099.99.99-a','0100.0.0-b'],['2026.13.0-a','2026.12.31-b'],['2026.1.0-a','2025.12.30-b']]) {
 const left=copy(base),right=copy(base);left.artifact.source.tag=a;right.artifact.source.tag=b;add('Date.UTC normalization '+a,[left],[right]);
}
const names=['@a','@A','@á','@ä','@z','@é','@😀'];
add('locale severity kind ordering',names.map(id=>({...copy(base),id,name:id})),names.slice().reverse().map((id,i)=>({...copy(base),id,name:id,role:i%2?'provider':'service',version:String(i+2),artifact:{source:{repo:'other/runtime',tag:'2020.1.1-old'},platforms:{}}})));
let seed=2466;
for (let i=0;i<80;i++) {
 const left=names.slice(0,4).map(id=>({...copy(base),id,name:id}));
 const right=[];
 for (const source of left) {
  seed=(Math.imul(seed,1664525)+1013904223)>>>0;
  if ((seed&7)===0) continue;
  const m=copy(source);
  if (seed&1) m.version='2';
  if (seed&2) m.artifact.source.repo='other/runtime';
  if (seed&4) m.artifact.source.tag='2025.1.2-old';
  if (seed&8) delete m.artifact.platforms['win32-x64'];
  if (seed&16) delete m.role;
  if (seed&32) delete m.artifact;
  right.push(m);
 }
 right.push({id:'app',name:'App',execservice:'@a',setup:{steps:{run:{execservice:'@unknown'}}}});
 add('mixed deterministic '+i,left,right);
}
for (const {name,request} of cases) {
 const expected=reference({...request,currentServices:request.currentServices.map(manifest=>({manifest})),targetServices:request.targetServices.map(manifest=>({manifest}))});
 const result=spawnSync(nativePath,[],{input:JSON.stringify(request),encoding:'utf8',env:{PATH:''},timeout:10000,maxBuffer:8*1024*1024});
 assert.equal(result.status,0,`${name}: ${result.stderr}`);
 assert.deepStrictEqual(JSON.parse(result.stdout),JSON.parse(JSON.stringify(expected)),name);
 assert.equal(result.stdout,JSON.stringify(expected)+"\n",name+" serialized JSON");
}
const valid=cases[1].request;
for (const input of [
 {...valid,unknown:true}, {...valid,currentServices:[base,base]},
 {...valid,currentServices:[{...base,id:''}]}, {...valid,currentServices:[{...base,artifact:null}]},
 {...valid,currentServices:[{...base,setup:{steps:[]}}]},
 {...valid,targetServices:[{id:'bad',name:'Bad',execservice:42}]},
 {...valid,currentServices:Array.from({length:1001},(_,i)=>({...base,id:'p'+i}))},
]) {
 const result=spawnSync(nativePath,[],{input:JSON.stringify(input),encoding:'utf8',env:{PATH:''},timeout:10000,maxBuffer:1024*1024});
 assert.notEqual(result.status,0);assert.equal(result.stdout,'');
}
assert.equal(hash(nativePath),nativeHash);assert.equal(hash(referencePath),referenceHash);assert.equal(hash(checkPath),checkHash);
assert.equal(git('rev-parse','HEAD'),source);assert.equal(git('status','--porcelain'),'');
console.log(JSON.stringify({classification:'pure-template-projection-only',sourceRevision:source,referenceSourceRevision:'ee34693d626b2dbc6a45c6a0bbd46d8c18db7049',referenceComparatorSha256:checkHash,comparisons:cases.length,negativeInputs:7,nativeSha256:nativeHash,referenceSha256:referenceHash,launcherAdmitted:false,effectsVerified:false}));
