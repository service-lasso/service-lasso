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
for(const value of [null,false,1,'',[],{}, {steps:null},{steps:false},{steps:[]},{steps:{}},{steps:{'':{}}},{steps:{'  ':{} }},{steps:{' x ': {},x:{description:'last'},'2':{},'1':{},' 3 ':{}}}]) add('setup shape '+JSON.stringify(value),{setup:value});
const step=(name,patch)=>add(name,{setup:{steps:{run:patch}}});
for(const field of ['description','executable','execservice','cwd','rerun','timeoutSeconds','args','depend_on','commandline','env','outputs','creates','fingerprint']) for(const value of [null,false,true,42,'',' ',' x ',[],{},[''],[' x '],['..'],['a/../b'],['C:foo'],['C:/foo'],['/abs'],{key:'value'},{key:['a','b']}]) step(field+' '+JSON.stringify(value),{[field]:value});
for(const rerun of ['manual','ifMissing','always','ifChanged','IFCHANGED']) for(const fingerprint of [undefined,[],['x'],[''],Array(32).fill('x'),Array(33).fill('x')]) step('rerun matrix '+JSON.stringify([rerun,fingerprint]),{rerun,fingerprint});
for(const field of ['outputs','creates','fingerprint']) for(const size of [0,1,32,33]) step(field+' size '+size,{[field]:Array(size).fill('out')});
for(const value of [-1,0,1,1.5,1e20,1e30,1e308]) step('timeout '+JSON.stringify(value),{timeoutSeconds:value});
for(const number of ['-0','0.9999999999999999','1.9999999999999998','9007199254740993','18446744073709551615','1.234567890123456789e30','1.0000000000000001e308']) {
 const raw='{"id":"svc","name":"Service","description":"Raw setup","setup":{"steps":{"run":{"timeoutSeconds":'+number+'}}}}';cases.push({name:'raw timeout '+number,input:JSON.parse(raw),raw});
}
for(const depend_on of [undefined,[],['x'],[' x '],['y']]) for(const local of [undefined,[],['x'],[' x '],['y']]) add('provider dependency '+JSON.stringify([depend_on,local]),{depend_on,setup:{steps:{run:{execservice:' x ',depend_on:local}}}});
const catalogInputs=[];
for(const entry of readdirSync(resolve(referenceRoot,'services'),{withFileTypes:true})) {
 if(!entry.isDirectory()||entry.name==='.service-lasso-removed')continue;
 const file=resolve(referenceRoot,'services',entry.name,'service.json'),bytes=readFileSync(file);
 catalogInputs.push([file,sha(bytes)]);cases.push({name:'actual '+entry.name,input:JSON.parse(bytes)});
}
let accepted=0,refused=0;
for(const {name,input,raw} of cases) {
 let expected;
 try {const normalized=validateServiceManifest(input,'qualified-service.json');expected=Object.fromEntries(['setup'].filter(key=>normalized[key]!==undefined).map(key=>[key,normalized[key]]));}
 catch {expected=null;}
 const result=spawnSync(native,['setup'],{input:raw??JSON.stringify(input),encoding:'utf8',env:{PATH:''},timeout:10000,maxBuffer:8*1024*1024});
 assert.equal(result.signal,null,name);
 if(expected===null){assert.notEqual(result.status,0,name);assert.equal(result.stdout,'');assert(!result.stderr.includes('do-not-log-env-canary'));refused++;}
 else{assert.equal(result.status,0,name+': '+result.stderr);assert.equal(result.stdout,JSON.stringify(expected)+'\n',name);accepted++;}
}
assert.equal(hash(native),nativeHash);assert.equal(hash(reference),referenceHash);
for(const [file,digest] of catalogInputs)assert.equal(hash(file),digest);
assert.equal(git('rev-parse','HEAD'),source);assert.equal(git('status','--porcelain'),'');
console.log(JSON.stringify({classification:'setup-step-declaration-metadata-only',sourceRevision:source,referenceSourceRevision:'ee34693d626b2dbc6a45c6a0bbd46d8c18db7049',nativeSha256:nativeHash,referenceSha256:referenceHash,comparisons:cases.length,accepted,refused,realCatalogManifests:catalogInputs.length,completeManifestAdmission:false,environmentResolved:false,providerExecuted:false,nativeDiscoveryEnabled:false,runtimeEnabled:false}));
