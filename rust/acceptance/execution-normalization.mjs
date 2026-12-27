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
for(const value of [null,false,42,'provider',{},[],[''],[' '],['\uFEFF'],['\u0085'],[' @runtime ','@runtime'],[42],['a',null]]) add('dependencies '+JSON.stringify(value),{depend_on:value});
for(const field of ['requires','provides','commandline']) for(const value of [null,false,42,[],{}, {name:''}, {name:' raw value '}, {name:42}, {' key ':' first ',key:' last '}, {' 2 ':'two',' 1 ':'one','01':'padded'}]) add(field+' '+JSON.stringify(value),{[field]:value});
for(const field of ['env','globalenv']) for(const value of [null,false,42,[],{}, {name:''}, {name:' raw value '}, {name:42},
 {name:[]},{name:[' raw value ']},{name:['']},{name:[' ']},{name:['\uFEFF']},{name:['\u0085']},{name:[false]},{name:[['nested']]},
 {' key ':[' first '],key:[' last ']},{name:['do-not-log-env-canary',42]}]) add(field+' '+JSON.stringify(value),{[field]:value});
for(const field of ['execservice','executable']) for(const value of [null,false,42,'',' ','\uFEFF','\u0085',' @runtime ']) add(field+' '+JSON.stringify(value),{[field]:value});
for(const value of [null,false,42,{},'args',[],[''],[' '],['\uFEFF'],['\u0085'],[' raw ','${UNRESOLVED}'],[42],['a',null]]) add('arguments '+JSON.stringify(value),{args:value});
for(const [depend_on,execservice] of [[[' @runtime '],' @runtime '],[['@other'],'@runtime'],[[], '@runtime'],[[' not portable '],'not portable'],[['@runtime','@runtime'],'@runtime']]) add('provider declaration '+JSON.stringify([depend_on,execservice]),{depend_on,execservice});
const raw='{"id":"svc","name":"Service","description":"Raw key order","env":{" 1 ":["first"],"1":["numeric"],"1 ":[" last "]," 0 ":[]},"requires":{" 1":"first","1":"numeric","1 ":"last"}}';
cases.push({name:'raw integer/trimmed key order',input:JSON.parse(raw),raw});
const catalogInputs=[];
for(const entry of readdirSync(resolve(referenceRoot,'services'),{withFileTypes:true})) {
 if(!entry.isDirectory()||entry.name==='.service-lasso-removed')continue;
 const file=resolve(referenceRoot,'services',entry.name,'service.json'),bytes=readFileSync(file);
 catalogInputs.push([file,sha(bytes)]);cases.push({name:'actual '+entry.name,input:JSON.parse(bytes)});
}
let accepted=0,refused=0;
for(const {name,input,raw} of cases) {
 let expected;
 try {const normalized=validateServiceManifest(input,'qualified-service.json');expected=Object.fromEntries(['depend_on','requires','provides','env','globalenv','execservice','executable','args','commandline'].filter(key=>normalized[key]!==undefined).map(key=>[key,normalized[key]]));}
 catch {expected=null;}
 const result=spawnSync(native,['execution'],{input:raw??JSON.stringify(input),encoding:'utf8',env:{PATH:''},timeout:10000,maxBuffer:8*1024*1024});
 assert.equal(result.signal,null,name);
 if(expected===null){assert.notEqual(result.status,0,name);assert.equal(result.stdout,'');assert(!result.stderr.includes('do-not-log-env-canary'));refused++;}
 else{assert.equal(result.status,0,name+': '+result.stderr);assert.equal(result.stdout,JSON.stringify(expected)+'\n',name);accepted++;}
}
assert.equal(hash(native),nativeHash);assert.equal(hash(reference),referenceHash);
for(const [file,digest] of catalogInputs)assert.equal(hash(file),digest);
assert.equal(git('rev-parse','HEAD'),source);assert.equal(git('status','--porcelain'),'');
console.log(JSON.stringify({classification:'dependency-command-metadata-only',sourceRevision:source,referenceSourceRevision:'ee34693d626b2dbc6a45c6a0bbd46d8c18db7049',nativeSha256:nativeHash,referenceSha256:referenceHash,comparisons:cases.length,accepted,refused,realCatalogManifests:catalogInputs.length,completeManifestAdmission:false,environmentResolved:false,providerExecuted:false,nativeDiscoveryEnabled:false,runtimeEnabled:false}));
