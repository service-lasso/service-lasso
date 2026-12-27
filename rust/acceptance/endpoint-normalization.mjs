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
const valid={id:'web',kind:'network',port:{}};
for(const value of [null,false,42,'',{},[],[null],[[]],[{}],[valid],[valid,valid],[valid,{...valid,id:'Web'}]]) add('endpoint shape '+JSON.stringify(value),{endpoints:value});
const fields={id:['a:b-c_d','a.b','1bad',' web '],kind:['network','url','mount','device',' network '],label:['',' Label '],bind:['',' 127.0.0.1 '],direction:['inbound','outbound'],transport:['tcp','udp'],protocol:['http','https','tcp','udp'],exposure:['local','lan','public'],required:[true,false],primary:[true,false],url:[' raw-url '],target:[' @provider.web ']};
for(const [field,values] of Object.entries(fields)) for(const value of [null,42,[],{},'',...values]) add(field+' '+JSON.stringify(value),{endpoints:[{...valid,[field]:value}]});
for(const field of ['env','globalenv','export','exports']) for(const value of [null,false,{},[]]) add('forbidden '+field,{endpoints:[{...valid,[field]:value}]});
for(const kind of ['url','mount','device']) for(const extra of [{},{url:' example '},{target:' @other '},{port:null},{port:{default:1}}]) add('kind requirement '+kind+JSON.stringify(extra),{endpoints:[{id:'web',kind,...extra}]});
for(const port of [null,false,42,[],{}, {default:0},{default:65535},{default:-1},{default:65536},{default:1.5},{default:'80'}, {strategy:'automatic'},{strategy:'preferred'},{strategy:'fixed'},{policy:'fixed'},{policy:' fixed '},{range:null},{range:{}},{range:{start:1,end:65535}},{range:{start:0,end:1}},{range:{start:2,end:1}},{range:{start:1,end:65536}},{range:{start:1.5,end:2}},{range:{start:1,end:null}}]) add('port '+JSON.stringify(port),{endpoints:[{...valid,port}]});
for(const number of ['0.0','65535e0','65535.00000000000000000000001','65535.99999999999999999999','1e999','-0']) {
 const raw='{"id":"svc","name":"Service","description":"Raw endpoint port","endpoints":[{"id":"web","kind":"network","port":{"default":'+number+'}}]}';
 cases.push({name:'raw port '+number,input:JSON.parse(raw),raw});
}
for(const number of ['0.9999999999999999','1.9999999999999998','9.999999999999999','10.000000000000001','65534.99999999999','65535.00000000001']) {
 const raw='{"id":"svc","name":"Service","description":"Raw port boundary","endpoints":[{"id":"web","kind":"network","port":{"default":'+number+'}}]}';
 cases.push({name:'exact port boundary '+number,input:JSON.parse(raw),raw});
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
 try {const normalized=validateServiceManifest(input,'qualified-service.json');expected=Object.fromEntries(['endpoints'].filter(key=>normalized[key]!==undefined).map(key=>[key,normalized[key]]));}
 catch {expected=null;}
 const result=spawnSync(native,['endpoints'],{input:raw??JSON.stringify(input),encoding:'utf8',env:{PATH:''},timeout:10000,maxBuffer:8*1024*1024});
 assert.equal(result.signal,null,name);
 if(expected===null){assert.notEqual(result.status,0,name);assert.equal(result.stdout,'');assert(!result.stderr.includes('do-not-log-env-canary'));refused++;}
 else{assert.equal(result.status,0,name+': '+result.stderr);assert.equal(result.stdout,JSON.stringify(expected)+'\n',name);accepted++;}
}
assert.equal(hash(native),nativeHash);assert.equal(hash(reference),referenceHash);
for(const [file,digest] of catalogInputs)assert.equal(hash(file),digest);
assert.equal(git('rev-parse','HEAD'),source);assert.equal(git('status','--porcelain'),'');
console.log(JSON.stringify({classification:'endpoint-metadata-only',sourceRevision:source,referenceSourceRevision:'ee34693d626b2dbc6a45c6a0bbd46d8c18db7049',nativeSha256:nativeHash,referenceSha256:referenceHash,comparisons:cases.length,accepted,refused,realCatalogManifests:catalogInputs.length,completeManifestAdmission:false,environmentResolved:false,providerExecuted:false,nativeDiscoveryEnabled:false,runtimeEnabled:false}));
