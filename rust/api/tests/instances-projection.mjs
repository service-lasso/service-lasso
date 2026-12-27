// Pure classified metadata only. No registry reading, connection selection or HTTP admission.
import assert from 'node:assert/strict';
import {readFile} from 'node:fs/promises';
import {resolve,dirname,join} from 'node:path';
import {pathToFileURL} from 'node:url';
import {createHash} from 'node:crypto';
import {spawnSync} from 'node:child_process';
assert.equal(process.argv.length,4);
const [native,reference]=process.argv.slice(2).map(p=>resolve(p));
const {projectLocalInstances}=await import(pathToFileURL(reference));
const root=resolve(import.meta.dirname,'../../..'),referenceRoot=resolve(dirname(reference),'../..');
const hash=b=>createHash('sha256').update(b).digest('hex');
const normalized=async p=>hash((await readFile(p,'utf8')).replaceAll('\r\n','\n'));
const current=join(root,'src/server/operator-v2-instances.ts'),prior=join(referenceRoot,'src/server/operator-v2-instances.ts');
assert.equal(await normalized(current),await normalized(prior));
const pins={native:hash(await readFile(native)),reference:hash(await readFile(reference)),source:await normalized(current)};
const git=(...args)=>{const p=spawnSync('git',args,{cwd:root,encoding:'utf8'});assert.equal(p.status,0);return p.stdout.trim();};
const sourceRevision=git('rev-parse','HEAD');assert.equal(git('status','--porcelain'),'');
const id='sl_0123456789abcdef',other='sl_0000000000000000',privateValue='PRIVATE-INSTANCE-FACTS';
const base={instanceId:id,apiUrl:'http://127.0.0.1:5050/private?token='+privateValue+'#fragment',apiPort:5050,startedAt:'2026-12-27T00:00:00Z',heartbeatAt:'2026-12-27T00:00:00Z',status:'active',token:privateValue,workspaceRoot:'/PRIVATE-INSTANCE-FACTS',generationId:privateValue};
const record=patch=>({...base,...patch});
const cases=[[],[record({})],[record({status:'stale'})],[record({status:'unknown'})],
 [record({instanceId:'foreign'})],[record({instanceId:'sl_0123456789abcdeF'})],[record({instanceId:id+'\n'})],
 [record({instanceId:other}),record({})],
 [record({}),record({startedAt:'2026-12-28',heartbeatAt:'2026-12-28T00:00:00Z'})],
 [record({status:'stale',startedAt:'z'}),record({startedAt:'a'})],
 [record({status:'stale',startedAt:'9',apiPort:5051,apiUrl:'http://localhost:5051'}),record({status:'stale',startedAt:'10'})],
 [record({status:'unknown',startedAt:'same',apiUrl:'http://localhost:5050'}),record({status:'unknown',startedAt:'same'})],
 [record({status:'unknown',startedAt:'😀'}),record({status:'unknown',startedAt:'\ue000',apiUrl:'http://localhost:5050'})],
];
for(const [apiUrl,apiPort]of [
 ['http://localhost:5050',5050],['http://LOCALHOST:5050/a?q=PRIVATE',5050],['http://[::1]:5050/private',5050],
 ['http://127.2.3.4:5050',5050],['http://127.1:5050',5050],['http://2130706433:5050',5050],['http://0x7f000001:5050',5050],
 ['http://127.0.0.1:80/a',80],['https://localhost:443',443],['http://localhost',80],
 ['http://example.com:5050',5050],['http://PRIVATE@127.0.0.1:5050',5050],['http://:PRIVATE@127.0.0.1:5050',5050],
 ['http://:@127.0.0.1:5050/private',5050],['http://localhost.:5050',5050],['ftp://127.0.0.1:5050',5050],
 ['http://[::ffff:127.0.0.1]:5050',5050],['not-a-url',5050],['http://127.0.0.1:5050',5051],
 ['http://localhost:0',0],['http://localhost',-1],['http://localhost',65536],
])cases.push([record({apiUrl,apiPort})]);
for(const heartbeatAt of ['2026-12-27T01:00:00+01:00','2026-12-27T00:00:00.123456789Z','1969-12-31T23:59:59.999999Z',
 '2026-12-27t00:00:00z','0000-01-01T00:00:00Z','not-a-date','invalid','  ','2016-12-31T23:59:60Z'])cases.push([record({heartbeatAt})]);
const frames=createHash('sha256');
function invoke(frame){const raw=JSON.stringify(frame);frames.update(raw+'\n');const p=spawnSync(native,[],{input:raw,env:{PATH:''},encoding:'utf8',timeout:15000,maxBuffer:4*1024*1024});assert.ifError(p.error);assert.equal(p.signal,null);return p;}
let compared=0;
for(const records of cases){
 const expected=projectLocalInstances(records),p=invoke({records});assert.equal(p.status,0,p.stderr);assert.equal(p.stderr,'');
 const result=JSON.parse(p.stdout);assert.equal(result.projectionOnly,true);assert.equal(result.registryAuthority,false);
 assert.deepEqual(result.rows,expected);assert.equal(JSON.stringify(result.rows),JSON.stringify(expected));
 assert(!p.stdout.includes(privateValue));compared++;
}
const limit=Array.from({length:4096},(_,i)=>record({instanceId:'sl_'+i.toString(16).padStart(16,'0')}));
const capped=invoke({records:limit});assert.equal(capped.status,0,capped.stderr);assert.deepEqual(JSON.parse(capped.stdout).rows,projectLocalInstances(limit));
let safety=0;
for(const patch of [{heartbeatAt:'2026-12-27'},{heartbeatAt:'2026-12-27T24:00:00Z'},
 {heartbeatAt:'2026-02-30T00:00:00Z'},{heartbeatAt:' 2026-12-27T00:00:00Z '},
 {heartbeatAt:'+010000-01-01T00:00:00Z'},{apiUrl:'http://127.0.0.1:5050/'+'a'.repeat(4096)}]){
 const records=[record(patch)];assert.equal(projectLocalInstances(records).length,1);
 const p=invoke({records});assert.equal(p.status,2);assert.equal(p.stdout,'');assert.equal(p.stderr,'instance projection unavailable\n');safety++;
}
let malformed=0;
for(const frame of [{records:[null]},{records:[record({status:'unsupported'})]},{records:[record({apiPort:'5050'})]},
 {records:[record({heartbeatAt:null})]},{records:[...limit,record({})]},{records:[],registryAuthority:true}]){
 const p=invoke(frame);assert.equal(p.status,2);assert.equal(p.stdout,'');assert.equal(p.stderr,'instance projection unavailable\n');malformed++;
}
assert.equal(hash(await readFile(native)),pins.native);assert.equal(hash(await readFile(reference)),pins.reference);assert.equal(await normalized(current),pins.source);
assert.equal(git('rev-parse','HEAD'),sourceRevision);assert.equal(git('status','--porcelain'),'');
console.log(JSON.stringify({sourceRevision,pins,compared,quotaPositive:4096,nativeSafetyDifferences:safety,malformedRefusals:malformed,framesSha256:frames.digest('hex'),projectionOnly:true,registryAuthority:false,registryReader:false,nativeHttp:false,rustClientConsumption:false,connectionSelected:false}));
