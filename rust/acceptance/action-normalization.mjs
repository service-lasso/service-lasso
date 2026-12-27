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
const action=(name,value)=>add(name,{actions:{run:value}});
for(const value of [null,false,1,'',[],{}, {'':{}},{' ':{}},{' x ':{label:'first'},x:{label:'last'},'2':{},'1':{},' 3 ':{}}])add('action shape '+JSON.stringify(value),{actions:value});
for(const value of [null,false,1,'',[],{}, {unknown:42}])action('entry shape '+JSON.stringify(value),value);
for(const field of ['label','description','mode','command','commandline','args','cwd','env','timeoutSeconds','requiredState','requiresConfirmation','manualOnly','permissions','steps','payload','schedules'])for(const value of [null,false,true,42,'',' ',' text ',[],{},[''],[' x '],{key:'value'},{key:['x']}])action(field+' '+JSON.stringify(value),{[field]:value});
for(const mode of ['built-in','command','workflow','handler','COMMAND'])for(const backing of [{},{command:'x'},{commandline:{}},{command:' '},{commandline:{host:'x'}}])action('backing '+JSON.stringify([mode,backing]),{mode,...backing});
for(const field of ['inline','references','allowMixed','required','schema','recordInlineFields'])for(const value of [null,false,true,42,'',[],{},[''],[' x ']])action('payload '+field+' '+JSON.stringify(value),{payload:{[field]:value}});
for(const type of [null,false,42,'string','integer','null','String',[],['string','null'],['string','string'],[null]])action('schema type '+JSON.stringify(type),{payload:{schema:{type}}});
for(const field of ['required','properties','additionalProperties'])for(const value of [null,false,true,42,'',[],{},[''],['x'],{'':{}},{' x ':{type:'string'},x:{type:'number'},'2':{},'1':{}}])action('schema '+field+' '+JSON.stringify(value),{payload:{schema:{[field]:value}}});
for(const field of ['id','type','actionId','run','condition','parameters'])for(const value of [null,false,true,42,'',' ',' x ',[],{}, {key:'x'}])action('step '+field+' '+JSON.stringify(value),{steps:[{id:'one',actionId:'other',[field]:value}]});
for(const value of ['always','on-success','service-lasso-action'])action('step accepted '+value,{steps:[{id:'one',actionId:'other',...(value==='service-lasso-action'?{type:value}:{run:value})}]});
for(const value of [null,false,42,'',[],{}, {'':{}},{s:{}},{s:{cron:'* * * * *'}}])action('schedule shape '+JSON.stringify(value),{schedules:value});
for(const field of ['label','enabled','cron','timezone','concurrencyPolicy','failurePolicy','parameters','action','actionId'])for(const value of [null,false,true,42,'',' ','x',[],{}, {key:'x'}])action('schedule '+field+' '+JSON.stringify(value),{schedules:{s:{cron:'* * * * *',[field]:value}}});
for(const cron of ['a b c d e','* * * *','* * * * *','* * * * * *','* * * * * * *',' *  *\t*\n* * ','*\ufeff* * * *','*\u0085* * * *'])action('cron '+JSON.stringify(cron),{schedules:{s:{cron}}});
for(const concurrencyPolicy of ['skip-if-running','allow-parallel'])for(const failurePolicy of ['record','retry','disable-schedule'])action('schedule enum '+JSON.stringify([concurrencyPolicy,failurePolicy]),{schedules:{s:{cron:'* * * * *',concurrencyPolicy,failurePolicy}}});
for(const number of ['-0','0.9999999999999999','1.9999999999999998','9007199254740993','18446744073709551615','100000000000000000000','1.234567890123456789e30','1.0000000000000001e308'])for(const place of ['timeout','step','schedule']) {
 const value=place==='timeout'?'"timeoutSeconds":'+number:place==='step'?'"steps":[{"id":"one","actionId":"other","parameters":{"2":2,"1":1,"nested":[{"value":'+number+'}]}}]':'"schedules":{"s":{"cron":"* * * * *","parameters":{"2":2,"1":1,"nested":[{"value":'+number+'}]}}}';
 const raw='{"id":"svc","name":"Service","description":"Raw action","actions":{"run":{'+value+'}}}';cases.push({name:'raw '+place+' '+number,input:JSON.parse(raw),raw});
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
 try {const normalized=validateServiceManifest(input,'qualified-service.json');expected=Object.fromEntries(['actions'].filter(key=>normalized[key]!==undefined).map(key=>[key,normalized[key]]));}
 catch {expected=null;}
 const result=spawnSync(native,['actions'],{input:raw??JSON.stringify(input),encoding:'utf8',env:{PATH:''},timeout:10000,maxBuffer:8*1024*1024});
 assert.equal(result.signal,null,name);
 if(expected===null){assert.notEqual(result.status,0,name);assert.equal(result.stdout,'');assert(!result.stderr.includes('do-not-log-env-canary'));refused++;}
 else{assert.equal(result.status,0,name+': '+result.stderr);assert.equal(result.stdout,JSON.stringify(expected)+'\n',name);accepted++;}
}
assert.equal(hash(native),nativeHash);assert.equal(hash(reference),referenceHash);
for(const [file,digest] of catalogInputs)assert.equal(hash(file),digest);
assert.equal(git('rev-parse','HEAD'),source);assert.equal(git('status','--porcelain'),'');
console.log(JSON.stringify({classification:'action-payload-schedule-declaration-metadata-only',sourceRevision:source,referenceSourceRevision:'ee34693d626b2dbc6a45c6a0bbd46d8c18db7049',nativeSha256:nativeHash,referenceSha256:referenceHash,comparisons:cases.length,accepted,refused,realCatalogManifests:catalogInputs.length,completeManifestAdmission:false,environmentResolved:false,providerExecuted:false,nativeDiscoveryEnabled:false,runtimeEnabled:false}));
