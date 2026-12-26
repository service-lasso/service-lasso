// Partial dependency/command metadata. Nothing is resolved, exported or executed.
import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {readFileSync,readdirSync} from 'node:fs';
import {dirname,resolve} from 'node:path';
import {fileURLToPath,pathToFileURL} from 'node:url';
import {spawnSync} from 'node:child_process';
assert.equal(process.argv.length,4);
const [native,reference]=process.argv.slice(2).map(p=>resolve(p));
const sha=bytes=>createHash('sha256').update(bytes).digest('hex'),hash=path=>sha(readFileSync(path));
const canonical=path=>sha(readFileSync(path,'utf8').replaceAll('\r\n','\n'));
const referenceRoot=resolve(dirname(reference),'../../..');
assert.equal(canonical(resolve(referenceRoot,'src/runtime/discovery/validateManifest.ts')),'5dd563508bb6092cf9b2823fa9557e3a627140dc4c6feb2d48c3ed65eca7ac7f');
assert.equal(canonical(resolve(referenceRoot,'package-lock.json')),'6ea5923c281245b9ac7f0c07bf87bb766ac1e8a2fadb66457f22d7706fe39b77');
const sourceRoot=fileURLToPath(new URL('../..',import.meta.url));
const git=(...args)=>{const p=spawnSync('git',args,{cwd:sourceRoot,encoding:'utf8'});assert.equal(p.status,0);return p.stdout.trim();};
const source=git('rev-parse','HEAD');assert.equal(git('status','--porcelain'),'');
const nativeHash=hash(native),referenceHash=hash(reference);
const {validateServiceManifest}=await import(pathToFileURL(reference));
const base={id:'svc',name:'Service',description:'Generated command metadata'};
const cases=[{name:'absent fields',input:base}];
const add=(name,patch)=>cases.push({name,input:{...base,...patch}});
for(const field of ['stdin','terminal']) {
 for(const value of [null,false,42,'',[],{}, {enabled:true},{enabled:false},{enabled:true,unknown:'ignored'}]) add(field+' shape '+JSON.stringify(value),{[field]:value});
 for(const value of [null,0,1,'true',[],{},true,false]) add(field+' enabled '+JSON.stringify(value),{[field]:{enabled:value}});
}
for(const value of [null,false,42,'',' direct ','DIRECT','direct','\uFEFFdirect']) add('stdin provider '+JSON.stringify(value),{stdin:{enabled:true,provider:value}});
for(const value of [null,false,true,0,1,'false',[],{}]) add('terminal readonly '+JSON.stringify(value),{terminal:{enabled:true,readOnly:value}});
for(const [field,min,max] of [['rows',1,1000],['cols',1,1000],['idleTimeoutMs',60000,86400000],['maxSessionMs',3600000,604800000]]) {
 for(const value of [null,false,true,'1',[],{},-1,0,min-1,min,min+1,min+.5,max-.5,max,max+1,1e30]) add('terminal '+field+' '+JSON.stringify(value),{terminal:{enabled:true,[field]:value}});
 for(const rawValue of [String(min)+'.0',String(max)+'e0','1e999','1.0000000000000000000000001','999.99999999999999999999999']) {
  const raw='{"id":"svc","name":"Service","description":"Raw numeric metadata","terminal":{"enabled":true,"'+field+'":'+rawValue+'}}';
  cases.push({name:'raw '+field+' '+rawValue,input:JSON.parse(raw),raw});
 }
}
// Original lexemes exercise the boundary before any JSON parse/stringify loss.
for(const n of [1,2,3,10,999,1000]) for(const digits of [15,16,17,18,19,20,25]) for(const delta of [-3,-2,-1,1,2,3]) {
 const scale=10n**BigInt(digits),integer=BigInt(n)*scale+BigInt(delta);
 const number=String(integer/scale)+'.'+String(integer%scale).padStart(digits,'0');
 const raw='{"id":"svc","name":"Service","description":"Raw rounding boundary","terminal":{"enabled":true,"rows":'+number+'}}';
 cases.push({name:'exact terminal boundary '+number,input:JSON.parse(raw),raw});
}
const catalogInputs=[];
for(const entry of readdirSync(resolve(referenceRoot,'services'),{withFileTypes:true})) {
 if(!entry.isDirectory()||entry.name==='.service-lasso-removed')continue;
 const file=resolve(referenceRoot,'services',entry.name,'service.json'),bytes=readFileSync(file);
 catalogInputs.push([file,sha(bytes)]);cases.push({name:'actual '+entry.name,input:JSON.parse(bytes)});
}
let accepted=0,refused=0;
for(const {name,input,raw} of cases) {
 let expected;
 try {const normalized=validateServiceManifest(input,'qualified-service.json');expected=Object.fromEntries(['stdin','terminal'].filter(key=>normalized[key]!==undefined).map(key=>[key,normalized[key]]));}
 catch {expected=null;}
 const result=spawnSync(native,['interactive'],{input:raw??JSON.stringify(input),encoding:'utf8',env:{PATH:''},timeout:10000,maxBuffer:8*1024*1024});
 assert.equal(result.signal,null,name);
 if(expected===null){assert.notEqual(result.status,0,name);assert.equal(result.stdout,'');assert(!result.stderr.includes('do-not-log-env-canary'));refused++;}
 else{assert.equal(result.status,0,name+': '+result.stderr);assert.equal(result.stdout,JSON.stringify(expected)+'\n',name);accepted++;}
}
assert.equal(hash(native),nativeHash);assert.equal(hash(reference),referenceHash);
for(const [file,digest] of catalogInputs)assert.equal(hash(file),digest);
assert.equal(git('rev-parse','HEAD'),source);assert.equal(git('status','--porcelain'),'');
console.log(JSON.stringify({classification:'stdin-terminal-metadata-only',sourceRevision:source,referenceSourceRevision:'ee34693d626b2dbc6a45c6a0bbd46d8c18db7049',nativeSha256:nativeHash,referenceSha256:referenceHash,comparisons:cases.length,accepted,refused,realCatalogManifests:catalogInputs.length,completeManifestAdmission:false,environmentResolved:false,providerExecuted:false,nativeDiscoveryEnabled:false,runtimeEnabled:false}));
