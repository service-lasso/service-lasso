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
const sample={namespace:'store',buckets:[{namespace:'store',kind:'service'}],imports:[{namespace:'store',ref:'store.KEY',as:'KEY'}],exports:[{namespace:'store',ref:'store.OUT',source:'opaque'}],accessPolicy:{serviceId:'svc',workspace:'work',grants:[{namespace:'store',operations:['resolve','create'],purpose:'fixture'}]},writeback:{generatedSecrets:[{ref:'store.OUT',source:'opaque'}]}};
const put=(name,b)=>add(name,{broker:b});
const mutate=(name,path,value)=>{const b=structuredClone(sample);let o=b;for(const key of path.slice(0,-1))o=o[key];o[path.at(-1)]=value;put(name,b);};
put('valid full',sample);
for(const value of [null,false,1,'',[],{}, {unknown:1}])put('shape '+JSON.stringify(value),value);
for(const path of [['enabled'],['namespace'],['buckets'],['imports'],['exports'],['accessPolicy'],['writeback'],['files'],['templates'],['accessPolicy','grants'],['writeback','generatedSecrets']]) for(const value of [null,false,1,'',[],{}])mutate(path.join('.')+' shape '+JSON.stringify(value),path,value);
for(const path of [['namespace'],['buckets',0,'namespace'],['imports',0,'namespace'],['exports',0,'namespace'],['accessPolicy','grants',0,'namespace']])for(const value of ['', ' ', 'a',' a/b ', 'a/0.a-b','a//b','0bad','_bad','a.b','a/../b','a/','a:bad','a\\b','\u0085a'])mutate('namespace '+path.join('.')+' '+JSON.stringify(value),path,value);
for(const path of [['imports',0,'ref'],['exports',0,'ref'],['writeback','generatedSecrets',0,'ref']])for(const value of ['', ' ', 'a.K',' a.K ', 'a.K.x','a.0','a.','a/KEY','a.KEY/next','0a.KEY','a..KEY','a._KEY','a.KEY-'])mutate('ref '+path.join('.')+' '+JSON.stringify(value),path,value);
for(const path of [['buckets',0,'kind'],['accessPolicy','grants',0,'scope'],['writeback','generatedSecrets',0,'operation']])for(const value of [null,false,1,'','service','workspace','app','shared','global','create','delete','resolve',' CREATE '])mutate('enum '+path.join('.')+' '+JSON.stringify(value),path,value);
for(const path of [['buckets',0,'description'],['imports',0,'as'],['exports',0,'source'],['accessPolicy','workspace'],['accessPolicy','serviceId'],['accessPolicy','grants',0,'purpose'],['writeback','auditReason'],['writeback','generatedSecrets',0,'source']])for(const value of [null,false,1,'',' ',' x ','svc'])mutate('text '+path.join('.')+' '+JSON.stringify(value),path,value);
for(const path of [['imports',0,'required'],['exports',0,'required'],['writeback','allowOverwrite'],['writeback','generatedSecrets',0,'required']])for(const value of [null,false,true,0,'true'])mutate('boolean '+path.join('.')+' '+JSON.stringify(value),path,value);
for(const path of [['accessPolicy','grants',0,'operations'],['accessPolicy','grants',0,'refs'],['writeback','allowedOperations'],['writeback','allowedNamespaces'],['writeback','allowedRefs']])for(const value of [null,false,'x',[],[''],['resolve'],['create'],['store'],['store.OUT'],['store.OUT','store.OUT'],['create','create'],['bad']])mutate('array '+path.join('.')+' '+JSON.stringify(value),path,value);
for(const name of ['buckets','imports','exports']){const b=structuredClone(sample);b[name].push(b[name][0]);put('duplicate '+name,b);}
{const b=structuredClone(sample);b.accessPolicy.grants.push(b.accessPolicy.grants[0]);put('duplicate grant',b);}
{const b=structuredClone(sample);b.writeback.generatedSecrets.push(b.writeback.generatedSecrets[0]);put('duplicate generated ref',b);}
for(const authority of [undefined,null,'broker','service','external',' Service '])for(const triple of [false,true])mutate('rotation '+JSON.stringify([authority,triple]),['imports',0,'rotationOwner'],{authority,...(triple?{serviceId:'owner',actionId:'rotate',rollbackActionId:'undo'}:{})});
for(const field of ['serviceId','actionId','rollbackActionId'])mutate('partial owner '+field,['imports',0,'rotationOwner'],{authority:'service',[field]:'only'});
for(const mode of [undefined,null,false,'restart','reload','action','manual','none',' Restart '])mutate('reaction '+JSON.stringify(mode),['imports',0,'onChange'],{mode});
for(const env of [undefined,{}, {KEY:'${store.KEY}'},{KEY:'wrong'},{KEY:['${store.KEY}']},{' KEY ':'${store.KEY}'}])for(const globalenv of [undefined,{}, {KEY:'opaque'}])add('alias matrix '+JSON.stringify([env,globalenv]),{broker:sample,env,globalenv});
for(const refs of [undefined,[],['store.KEY'],['store.OUT'],['store.KEY','store.OUT']])for(const operations of [[],['resolve'],['create'],['resolve','create']]){const b=structuredClone(sample);b.accessPolicy.grants[0]={namespace:'store',refs,operations,purpose:'fixture'};put('grant matrix '+JSON.stringify([refs,operations]),b);}
const catalogInputs=[];
for(const entry of readdirSync(resolve(referenceRoot,'services'),{withFileTypes:true})) {
 if(!entry.isDirectory()||entry.name==='.service-lasso-removed')continue;
 const file=resolve(referenceRoot,'services',entry.name,'service.json'),bytes=readFileSync(file);
 catalogInputs.push([file,sha(bytes)]);cases.push({name:'actual '+entry.name,input:JSON.parse(bytes)});
}
let accepted=0,refused=0;
for(const {name,input,raw} of cases) {
 let expected;
 try {const normalized=validateServiceManifest(input,'qualified-service.json');expected=Object.fromEntries(['broker'].filter(key=>normalized[key]!==undefined).map(key=>[key,normalized[key]]));}
 catch {expected=null;}
 const result=spawnSync(native,['broker'],{input:raw??JSON.stringify(input),encoding:'utf8',env:{PATH:''},timeout:10000,maxBuffer:8*1024*1024});
 assert.equal(result.signal,null,name);
 if(expected===null){assert.notEqual(result.status,0,name);assert.equal(result.stdout,'');assert(!result.stderr.includes('do-not-log-env-canary'));refused++;}
 else{assert.equal(result.status,0,name+': '+result.stderr);assert.equal(result.stdout,JSON.stringify(expected)+'\n',name);accepted++;}
}
assert.equal(hash(native),nativeHash);assert.equal(hash(reference),referenceHash);
for(const [file,digest] of catalogInputs)assert.equal(hash(file),digest);
assert.equal(git('rev-parse','HEAD'),source);assert.equal(git('status','--porcelain'),'');
console.log(JSON.stringify({classification:'broker-declaration-metadata-only',sourceRevision:source,referenceSourceRevision:'ee34693d626b2dbc6a45c6a0bbd46d8c18db7049',nativeSha256:nativeHash,referenceSha256:referenceHash,comparisons:cases.length,accepted,refused,realCatalogManifests:catalogInputs.length,completeManifestAdmission:false,environmentResolved:false,providerExecuted:false,nativeDiscoveryEnabled:false,runtimeEnabled:false}));
