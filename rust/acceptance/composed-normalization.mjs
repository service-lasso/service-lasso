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
const dense={...base,version:' 1 ',role:'service',enabled:true,autostart:false,serviceorder:0,execconfig:{serviceorder:2},depend_on:[' @provider '],requires:{R:' source '},provides:{P:' output '},execservice:' @provider ',executable:' bin/app ',args:[' x ',''],commandline:{' linux ':' raw '},env:{KEY:'${store.KEY}'},globalenv:{OUT:'opaque'},healthchecks:[{id:'proc',type:'process'},{id:'http',type:'http',url:'http://opaque.invalid/',expected_status:200.25}],outputvarregex:{CAP:'(?<name>a)\\k<name>'},broker:{imports:[{namespace:'store',ref:'store.KEY',as:'KEY'}]},endpoints:[{id:'web',kind:'url',url:'http://opaque.invalid'}],ingress:{domain:'demo.local',proxy:{type:'http',endpoint:'web'}},ports:{' HTTP ':8123},portmapping:{HOST:8123},urls:[{label:' UI ',url:' opaque ',kind:' web '}],logSources:[{id:'out',label:'Output',type:'file',path:'out.log',format:'text'}],stdin:{enabled:true},terminal:{enabled:true},monitoring:{enabled:true,intervalSeconds:1},restartPolicy:{maxAttempts:0},doctor:{enabled:true},hooks:{preRestart:[]},actions:{run:{mode:'command',command:' echo ',args:[' x '],payload:{inline:true,schema:{type:'object',properties:{' n ':{type:'number'}}}},schedules:{hour:{cron:'* * * * *',parameters:{v:1e20}}}}},setup:{steps:{prepare:{execservice:'@provider',creates:[' out '],outputs:['out'],fingerprint:[' template '],rerun:'ifChanged',timeoutSeconds:1}}},files:{enabled:true,roots:[{id:'data',label:'Data',path:'out'}]},isolation:{mode:'direct',require:'none',workspace:['.']},updates:{mode:'install',track:'latest',installWindow:{start:'01:00',end:'02:00',days:['mon']},runningService:'skip'},artifact,install:{files:[{path:'out',content:'literal'}]},config:{templates:[{source:'template',target:'out'}]}};
assert.ok(validateServiceManifest(dense,'qualified-service.json'),'dense canonical seed');
cases.push({name:'all combined domains',input:dense});
for(const key of Object.keys(dense))if(!['id','name','description'].includes(key))for(const value of [null,false,42,'',[],{}])cases.push({name:'dense '+key+' '+JSON.stringify(value),input:{...dense,[key]:value}});
for(const [name,patch] of [['undeclared provider',{depend_on:[]}],['provider health selection',{role:'provider'}],['health conflict',{healthcheck:{type:'process'}}],['setup provider absent',{setup:{steps:{p:{execservice:'other'}}}}],['broker alias collision',{env:{KEY:'different'}}],['broker global alias collision',{globalenv:{KEY:'opaque'}}],['updates artifact absent',{artifact:undefined}],['top-level schedules',{schedules:{}}]])cases.push({name,input:{...dense,...patch}});
for(const number of ['-0','0.416231774003369099','0.9999999999999999','1.0000000000000001','9007199254740993','18446744073709551615','100000000000000000000','1.234567890123456789e30','1.0000000000000001e308']){
 const text=JSON.stringify(dense).replace('"v":100000000000000000000','"v":'+number);
 cases.push({name:'raw parameter '+number,input:JSON.parse(text),raw:text});
}
for(const pattern of [String.raw`(?<𝒜>a)\k<𝒜>`,String.raw`\k<𝒜>(?<𝒜>a)`,String.raw`(?<\u{1d49c}>a)\k<𝒜>`,String.raw`(?<𝒜>a)|(?<\u{1d49c}>b)`,String.raw`[😀-😁]`])add('Unicode capture integration '+pattern,{outputvarregex:{VALUE:pattern}});
const catalogInputs=[];
for(const entry of readdirSync(resolve(referenceRoot,'services'),{withFileTypes:true})) {
 if(!entry.isDirectory()||entry.name==='.service-lasso-removed')continue;
 const file=resolve(referenceRoot,'services',entry.name,'service.json'),bytes=readFileSync(file);
 catalogInputs.push([file,sha(bytes)]);cases.push({name:'actual '+entry.name,input:JSON.parse(bytes)});
}
let accepted=0,refused=0;
for(const {name,input,raw} of cases) {
 let expected;
 try {const normalized=validateServiceManifest(input,'qualified-service.json');expected=normalized;}
 catch {expected=null;}
 const result=spawnSync(native,['composed'],{input:raw??JSON.stringify(input),encoding:'utf8',env:{PATH:''},timeout:10000,maxBuffer:8*1024*1024});
 assert.equal(result.signal,null,name);
 if(expected===null){assert.notEqual(result.status,0,name);assert.equal(result.stdout,'');assert(!result.stderr.includes('do-not-log-env-canary'));refused++;}
 else{assert.equal(result.status,0,name+': '+result.stderr);assert.equal(result.stdout,JSON.stringify(expected)+'\n',name);accepted++;}
}
const nativeEnvelope=[
 ['pattern byte quota',{outputvarregex:{VALUE:'a'.repeat(4097)}}],
 ['group quota',{outputvarregex:{VALUE:'(a)'.repeat(129)}}],
 ['nesting quota',{outputvarregex:{VALUE:'('.repeat(65)+'a'+')'.repeat(65)}}],
 ['alternative quota',{outputvarregex:{VALUE:Array(130).fill('a').join('|')}}],
 ['declaration quota',{outputvarregex:Object.fromEntries(Array.from({length:33},(_,i)=>['V'+i,'a']))}],
 ['total pattern quota',{outputvarregex:Object.fromEntries(Array.from({length:32},(_,i)=>['V'+i,'a'.repeat(1025)]))}]
];
for(const [name,patch] of nativeEnvelope){
 const input={...base,...patch};assert.ok(validateServiceManifest(input,'qualified-service.json'));
 const result=spawnSync(native,['composed'],{input:JSON.stringify(input),encoding:'utf8',env:{PATH:''},timeout:10000,maxBuffer:8*1024*1024});
 assert.equal(result.signal,null,name);assert.notEqual(result.status,0,name);assert.equal(result.stdout,'',name);assert.equal(result.stderr,'metadata normalization refused\n',name);
}
let nested=0;for(let i=0;i<33;i++)nested=[nested];
const inputEnvelope=[
 ['duplicate keys','{"id":"svc","name":"Service","description":"Bounded native refusal","version":"first","version":"last"}'],
 ['unpaired surrogate name',String.raw`{"id":"svc","name":"\ud800","description":"Bounded native refusal"}`],
 ['ignored overflowing number','{"id":"svc","name":"Service","description":"Bounded native refusal","ignored":1e999}'],
 ['object quota',JSON.stringify({...base,...Object.fromEntries(Array.from({length:257},(_,i)=>['extra'+i,i]))})],
 ['array quota',JSON.stringify({...base,ignored:Array(4097).fill(0)})],
 ['depth quota',JSON.stringify({...base,ignored:nested})],
 ['string quota',JSON.stringify({...base,ignored:'x'.repeat(1024*1024+1)})],
 ['byte quota',JSON.stringify({...base,ignored:'x'.repeat(4*1024*1024)})],
];
for(const [name,raw] of inputEnvelope) {
 const input=JSON.parse(raw);
 validateServiceManifest(input,'qualified-service.json');
 const result=spawnSync(native,["composed"],{input:raw,encoding:'utf8',env:{PATH:''},timeout:10000,maxBuffer:8*1024*1024});
 assert.equal(result.signal,null,name);assert.notEqual(result.status,0,name);
 assert.equal(result.stdout,'',name);assert.equal(result.stderr,'metadata normalization refused\n',name);
}
assert.equal(hash(native),nativeHash);assert.equal(hash(reference),referenceHash);
for(const [file,digest] of catalogInputs)assert.equal(hash(file),digest);
assert.equal(git('rev-parse','HEAD'),source);assert.equal(git('status','--porcelain'),'');
console.log(JSON.stringify({classification:'example-only-composed-metadata-qualification',sourceRevision:source,referenceSourceRevision:'ee34693d626b2dbc6a45c6a0bbd46d8c18db7049',nativeSha256:nativeHash,referenceSha256:referenceHash,comparisons:cases.length,accepted,refused,referenceAcceptedNativeRefused:nativeEnvelope.length+inputEnvelope.length,realCatalogManifests:catalogInputs.length,completeManifestAdmission:false,environmentResolved:false,providerExecuted:false,nativeDiscoveryEnabled:false,runtimeEnabled:false}));
