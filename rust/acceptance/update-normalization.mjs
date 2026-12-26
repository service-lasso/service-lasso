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
const artifact={kind:'archive',source:{type:'github-release',repo:'owner/runtime',tag:'v1'},platforms:{default:{assetName:'runtime.tar.gz',archiveType:'tar.gz'}}};
const installWindow={start:'01:00',end:'02:30'};
for(const value of [null,false,1,'',[],{}, {unknown:1}]) add('update shape '+JSON.stringify(value),{updates:value});
for(const enabled of [undefined,null,false,true,1,'true']) for(const mode of [undefined,null,false,'disabled','notify','download','install','NOTIFY',' notify ']) for(const track of [undefined,'pinned','latest','named']) add('mode matrix '+JSON.stringify([enabled,mode,track]),{artifact,updates:{enabled,mode,track, ...(mode==='install'?{installWindow,runningService:'skip'}:{})}});
for(const value of [undefined,null,false,42,'',' ','pinned',' latest ','named']) add('track '+JSON.stringify(value),{artifact,updates:{mode:'notify',track:value}});
for(const value of [null,false,true,'60',[],{},-1,0,59,60,60.5,1e20,1e308]) add('interval '+JSON.stringify(value),{updates:{checkIntervalSeconds:value}});
for(const number of ['59.99999999999999','60.00000000000001','9007199254740993','18446744073709551615','1.0000000000000001e308']) {
 const raw='{"id":"svc","name":"Service","description":"Raw update","updates":{"checkIntervalSeconds":'+number+'}}';cases.push({name:'raw interval '+number,input:JSON.parse(raw),raw});
}
for(const value of [undefined,null,false,42,'skip','require-stopped','stop-start','restart',' Restart ']) add('running '+JSON.stringify(value),{artifact,updates:{mode:'install',track:'latest',installWindow,runningService:value}});
for(const value of [undefined,null,false,42,'',[],{},installWindow]) add('window '+JSON.stringify(value),{artifact,updates:{mode:'install',track:'latest',installWindow:value,runningService:'skip'}});
for(const field of ['start','end']) for(const value of [null,false,42,'','0:00','00:0','00:00','23:59','24:00','01:60',' 01:00 ','\ufeff01:00\ufeff','\u008501:00','01:00:00']) add('window '+field+' '+JSON.stringify(value),{artifact,updates:{mode:'install',track:'latest',installWindow:{...installWindow,[field]:value},runningService:'skip'}});
for(const days of [null,false,1,'mon',{},[],['mon'],['mon','mon'],['sun','mon'],['Mon'],[' mon '],[null]]) add('days '+JSON.stringify(days),{artifact,updates:{mode:'install',track:'latest',installWindow:{...installWindow,days},runningService:'restart'}});
for(const timezone of [null,false,1,[],{},'', ' UTC ', 'Not/A/Timezone']) add('timezone '+JSON.stringify(timezone),{artifact,updates:{mode:'install',track:'latest',installWindow:{...installWindow,timezone},runningService:'restart'}});
for(const value of [undefined,null,false,{},artifact]) add('active artifact '+JSON.stringify(value),{artifact:value,updates:{mode:'notify',track:'latest'}});
const catalogInputs=[];
for(const entry of readdirSync(resolve(referenceRoot,'services'),{withFileTypes:true})) {
 if(!entry.isDirectory()||entry.name==='.service-lasso-removed')continue;
 const file=resolve(referenceRoot,'services',entry.name,'service.json'),bytes=readFileSync(file);
 catalogInputs.push([file,sha(bytes)]);cases.push({name:'actual '+entry.name,input:JSON.parse(bytes)});
}
let accepted=0,refused=0;
for(const {name,input,raw} of cases) {
 let expected;
 try {const normalized=validateServiceManifest(input,'qualified-service.json');expected=Object.fromEntries(['updates'].filter(key=>normalized[key]!==undefined).map(key=>[key,normalized[key]]));}
 catch {expected=null;}
 const result=spawnSync(native,['updates'],{input:raw??JSON.stringify(input),encoding:'utf8',env:{PATH:''},timeout:10000,maxBuffer:8*1024*1024});
 assert.equal(result.signal,null,name);
 if(expected===null){assert.notEqual(result.status,0,name);assert.equal(result.stdout,'');assert(!result.stderr.includes('do-not-log-env-canary'));refused++;}
 else{assert.equal(result.status,0,name+': '+result.stderr);assert.equal(result.stdout,JSON.stringify(expected)+'\n',name);accepted++;}
}
assert.equal(hash(native),nativeHash);assert.equal(hash(reference),referenceHash);
for(const [file,digest] of catalogInputs)assert.equal(hash(file),digest);
assert.equal(git('rev-parse','HEAD'),source);assert.equal(git('status','--porcelain'),'');
console.log(JSON.stringify({classification:'update-policy-declaration-metadata-only',sourceRevision:source,referenceSourceRevision:'ee34693d626b2dbc6a45c6a0bbd46d8c18db7049',nativeSha256:nativeHash,referenceSha256:referenceHash,comparisons:cases.length,accepted,refused,realCatalogManifests:catalogInputs.length,completeManifestAdmission:false,environmentResolved:false,providerExecuted:false,nativeDiscoveryEnabled:false,runtimeEnabled:false}));
