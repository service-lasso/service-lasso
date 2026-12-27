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
const kinds=[{type:'process'},{type:'http',url:' http://opaque.invalid/ '},{type:'tcp'},{type:'udp',address:' host:123 ',send:' ping ',expect:' pong '},{type:'file',file:' ../opaque '},{type:'variable',variable:' APP_VALUE '}];
for(const value of [null,false,42,'',[],{},...kinds]) add('singular '+JSON.stringify(value),{healthcheck:value});
for(const value of [null,false,42,'',{},[],[null],[{}],[{type:'process'}],...kinds.map(k=>[{...k,id:' check '}])]) add('plural '+JSON.stringify(value),{healthchecks:value});
for(const kind of kinds) for(const field of ['id','required','interval','retries','start_period','timeout']) for(const value of [null,false,true,42,'',[],{},' check ',0,1,1.5,1e30]) add(kind.type+' shared '+field+' '+JSON.stringify(value),{healthcheck:{...kind,[field]:value}});
for(const field of ['url','expected_status','cookies']) for(const value of [null,false,42,'',[],{},' ','\uFEFF','\u0085',200,200.5,-1,{KEY:' raw '},{KEY:42},{' 1 ':'first','1':'numeric','1 ':'last'}]) add('http '+field+' '+JSON.stringify(value),{healthcheck:{type:'http',url:'opaque',[field]:value}});
for(const type of ['tcp','udp']) for(const extra of [{},{host:'host'},{port:80},{host:' host ',port:80},{host:'h',port:' ${PORT} '},{address:' endpoint '},{address:'endpoint',host:'h',port:80},{tcphost:null},{tcpport:80},{host:'h',port:0},{host:'h',port:65535},{host:'h',port:65536},{host:'h',port:1.5},{host:'h',port:' '},{host:null,port:80},{address:null}]) add(type+' location '+JSON.stringify(extra),{healthcheck:{type,...(type==='udp'?{send:' ping ',expect:' pong '}:{}),...extra}});
for(const role of ['service','provider']) for(const checks of [[{type:'process',id:'p'}],[{type:'process',id:'p'},{type:'file',file:'f',id:'f'}],[{type:'file',file:'f',id:'f',required:false},{type:'process',id:'p'}],[{type:'file',file:'f',id:'f',required:false}],[{type:'process',id:'p'},{type:'process',id:' p '}],[{type:'process',id:'p'},{type:'process',id:'P'}]]) add('selection '+role+JSON.stringify(checks),{role,healthchecks:checks});
add('mutually exclusive',{healthcheck:{type:'process'},healthchecks:[{type:'process',id:'p'}]});
for(const number of ['-0','0.416231774003369099','0.9999999999999999','1.0000000000000001','18446744073709551615','1e30','1e308','1e-324']) {
 for(const field of ['expected_status','interval']) {
  const raw='{"id":"svc","name":"Service","description":"Raw health number","healthcheck":{"type":"http","url":"opaque","'+field+'":'+number+'}}';
  cases.push({name:'raw health '+field+' '+number,input:JSON.parse(raw),raw});
 }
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
 try {const normalized=validateServiceManifest(input,'qualified-service.json');expected=Object.fromEntries(['healthcheck','healthchecks'].filter(key=>normalized[key]!==undefined).map(key=>[key,normalized[key]]));}
 catch {expected=null;}
 const result=spawnSync(native,['health'],{input:raw??JSON.stringify(input),encoding:'utf8',env:{PATH:''},timeout:10000,maxBuffer:8*1024*1024});
 assert.equal(result.signal,null,name);
 if(expected===null){assert.notEqual(result.status,0,name);assert.equal(result.stdout,'');assert(!result.stderr.includes('do-not-log-env-canary'));refused++;}
 else{assert.equal(result.status,0,name+': '+result.stderr);assert.equal(result.stdout,JSON.stringify(expected)+'\n',name);accepted++;}
}
assert.equal(hash(native),nativeHash);assert.equal(hash(reference),referenceHash);
for(const [file,digest] of catalogInputs)assert.equal(hash(file),digest);
assert.equal(git('rev-parse','HEAD'),source);assert.equal(git('status','--porcelain'),'');
console.log(JSON.stringify({classification:'healthcheck-declaration-metadata-only',sourceRevision:source,referenceSourceRevision:'ee34693d626b2dbc6a45c6a0bbd46d8c18db7049',nativeSha256:nativeHash,referenceSha256:referenceHash,comparisons:cases.length,accepted,refused,realCatalogManifests:catalogInputs.length,completeManifestAdmission:false,environmentResolved:false,providerExecuted:false,nativeDiscoveryEnabled:false,runtimeEnabled:false}));
