// N1 primitives only: no complete manifest, discovery, Runtime or path admission.
import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {readFileSync,readdirSync,lstatSync} from 'node:fs';
import {dirname,resolve} from 'node:path';
import {fileURLToPath,pathToFileURL} from 'node:url';
import {spawnSync} from 'node:child_process';
assert.equal(process.argv.length,4,'native primitive and reference validator required');
const [native,reference]=process.argv.slice(2).map(p=>resolve(p));
const sha=bytes=>createHash('sha256').update(bytes).digest('hex');
const hash=path=>sha(readFileSync(path));
const canonical=path=>sha(readFileSync(path,'utf8').replaceAll('\r\n','\n'));
const referenceRoot=resolve(dirname(reference),'../../..');
assert.equal(canonical(resolve(referenceRoot,'src/runtime/discovery/validateManifest.ts')),'5dd563508bb6092cf9b2823fa9557e3a627140dc4c6feb2d48c3ed65eca7ac7f');
assert.equal(canonical(resolve(referenceRoot,'package-lock.json')),'6ea5923c281245b9ac7f0c07bf87bb766ac1e8a2fadb66457f22d7706fe39b77');
const sourceRoot=fileURLToPath(new URL('../..',import.meta.url));
const git=(...args)=>{const p=spawnSync('git',args,{cwd:sourceRoot,encoding:'utf8'});assert.equal(p.status,0);return p.stdout.trim();};
const source=git('rev-parse','HEAD');assert.equal(git('status','--porcelain'),'');
const nativeHash=hash(native),referenceHash=hash(reference);
const {validateServiceManifest}=await import(pathToFileURL(reference));
const base={id:'svc',name:'Service',description:'Generated metadata primitive'};
const cases=[base,null,false,[],{}, {futureIgnored:{value:1},...base}];
const variant=(key,value)=>cases.push({...base,[key]:value});
for(const id of [' svc ','\uFEFFsvc\uFEFF','@service','a'.repeat(128),'@'+'a'.repeat(127),
 'a'.repeat(129),'@'+'a'.repeat(128),'',' ','\uFEFF','\u0085svc','a b','../svc',
 '.svc','svc.','_svc','@@svc','@','é','svc😀','CON','con.txt','@CoN.file','PRN','AUX',
 'NUL','COM1','COM9.txt','LPT1','LPT9.txt','COM0','LPT0','COM10','CONx','a-b_c.d',
 null,false,42,{},[]]) variant('id',id);
for(const field of ['name','description']) {
 for(const value of ['', ' ', '\uFEFF', '\u0085', '\uFEFF Good \u00A0', '😀'.repeat(300),
  null,false,42,{},[], 'literal\u0000metadata']) variant(field,value);
 const missing={...base};delete missing[field];cases.push(missing);
}
for(const field of ['version','enabled','autostart','role']) {
 for(const value of [null,false,true,0,1,'',' ','1','service','provider',' provider ',{},[],
  '\uFEFF raw version \u0085','do-not-log-header-canary']) variant(field,value);
}
for(const value of [null,false,true,[],{},'legacy']) variant('schedules',value);
for(const role of ['service','provider']) for(const enabled of [true,false]) for(const autostart of [true,false])
 cases.push({...base,role,enabled,autostart,version:' raw version '});
const catalog=resolve(referenceRoot,'services');
const catalogInputs=[];
for(const entry of readdirSync(catalog,{withFileTypes:true})) {
 if(!entry.isDirectory() || entry.name==='.service-lasso-removed') continue;
 const file=resolve(catalog,entry.name,'service.json');assert(lstatSync(file).isFile());
 const bytes=readFileSync(file);catalogInputs.push([file,sha(bytes)]);cases.push(JSON.parse(bytes));
}
let accepted=0,refused=0;
for(const [index,input] of cases.entries()) {
 let expected;
 try {
  const normalized=validateServiceManifest(input,'qualified-service.json');
  expected=Object.fromEntries(['id','name','description','version','role','enabled','autostart']
   .filter(key=>normalized[key]!==undefined).map(key=>[key,normalized[key]]));
 } catch { expected=null; }
 const result=spawnSync(native,[],{input:JSON.stringify(input),encoding:'utf8',env:{PATH:''},timeout:10000,maxBuffer:8*1024*1024});
 assert.equal(result.signal,null,'owned primitive process '+index);
 if(expected===null) {
  assert.notEqual(result.status,0,'expected canonical refusal '+index);assert.equal(result.stdout,'');
  assert(!result.stderr.includes('do-not-log-header-canary'));refused++;
 } else {
  assert.equal(result.status,0,'canonical acceptance '+index+': '+result.stderr);
  assert.equal(result.stdout,JSON.stringify(expected)+'\n','normalized metadata '+index);accepted++;
 }
}
const oversized=JSON.stringify({...base,name:'x'.repeat(4*1024*1024+1)});
const limited=spawnSync(native,[],{input:oversized,encoding:'utf8',env:{PATH:''},timeout:10000,maxBuffer:1024*1024});
assert.notEqual(limited.status,0);assert.equal(limited.stdout,'');
assert.equal(hash(native),nativeHash);assert.equal(hash(reference),referenceHash);
assert.equal(git('rev-parse','HEAD'),source);assert.equal(git('status','--porcelain'),'');
for(const [file,digest] of catalogInputs) assert.equal(hash(file),digest);
console.log(JSON.stringify({classification:'canonical-header-primitives-only',sourceRevision:source,
 referenceSourceRevision:'ee34693d626b2dbc6a45c6a0bbd46d8c18db7049',nativeSha256:nativeHash,
 referenceSha256:referenceHash,comparisons:cases.length,accepted,refused,realCatalogHeaders:catalogInputs.length,boundedRefusals:1,
 completeManifestAdmission:false,nativeDiscoveryEnabled:false,runtimeEnabled:false}));
