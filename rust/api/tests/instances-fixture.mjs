// Explicit marked generated source only. No account-home/workspace/process capture.
import assert from 'node:assert/strict';
import {mkdtemp,writeFile,readFile,readdir,rm,mkdir,chmod,symlink,link} from 'node:fs/promises';
import {join,resolve} from 'node:path';
import {tmpdir} from 'node:os';
import {pathToFileURL} from 'node:url';
import {createHash} from 'node:crypto';
import {spawnSync} from 'node:child_process';
assert.equal(process.argv.length,4);
const [native,referenceRoot]=process.argv.slice(2).map(p=>resolve(p));
const registryModule=join(referenceRoot,'dist/runtime/instance/registry.js');
const projectionModule=join(referenceRoot,'dist/server/operator-v2-instances.js');
const {readRuntimeInstanceRegistry}=await import(pathToFileURL(registryModule));
const {projectLocalInstances}=await import(pathToFileURL(projectionModule));
const sourceRoot=resolve(import.meta.dirname,'../../..');
const hash=b=>createHash('sha256').update(b).digest('hex');
const pins={native:hash(await readFile(native)),registry:hash(await readFile(registryModule)),projection:hash(await readFile(projectionModule))};
for(const name of ['src/runtime/instance/registry.ts','src/server/operator-v2-instances.ts'])assert.equal((await readFile(join(sourceRoot,name),'utf8')).replaceAll('\r\n','\n'),(await readFile(join(referenceRoot,name),'utf8')).replaceAll('\r\n','\n'));
const git=(...args)=>{const p=spawnSync('git',args,{cwd:sourceRoot,encoding:'utf8'});assert.equal(p.status,0);return p.stdout.trim();};
const revision=git('rev-parse','HEAD');assert.equal(git('status','--porcelain'),'');
const root=await mkdtemp(join(tmpdir(),'instances-terminal-'));
const state=join(root,'.service-lasso');await mkdir(state,{mode:0o700});
const marker=join(root,'.generated-instance-registry');await writeFile(marker,'service-lasso-instance-registry-fixture.v1\n',{mode:0o600});
const file=join(state,'instances.json');
const old=process.env.SERVICE_LASSO_INSTANCE_REGISTRY_PATH;
const PRIVATE='PRIVATE-REGISTRY-FACTS';
const base={instanceId:'sl_0123456789abcdef',servicesRoot:join(root,PRIVATE,'catalog'),workspaceRoot:join(root,PRIVATE,'workspace'),apiUrl:'http://127.0.0.1:5050/private?'+PRIVATE,apiPort:5050,pid:123,startedAt:'2026-12-27T00:00:00Z',updatedAt:'2026-12-27T00:00:01Z',phase:'stopped'};
const row=patch=>({...base,...patch});
const cases=[{instances:[]},{instances:[null,{},row({})]},
 ...['stopped','failed','superseded'].map(phase=>({instances:[row({phase})]})),
 {instances:[row({phase:undefined,status:'unknown'})]},
 {instances:[row({phase:'running',status:'stale',staleReason:'stopped'})]},
 {instances:[row({heartbeatAt:null})]}, {instances:[row({heartbeatAt:''})]},
 {instances:[row({pid:0})]}, {instances:[row({pid:-1})]},
 {instances:[row({apiPort:0})]}, {instances:[row({apiPort:-1})]},
 {instances:[row({apiPort:65536})]}, {instances:[row({apiPort:5050.0})]},
 {instances:[row({workspaceRoot:''})]}, {instances:[row({instanceId:'foreign'})]},
 {instances:[row({}),row({startedAt:'2026-12-28',heartbeatAt:'2026-12-28T00:00:00Z'})]},
 {instances:[row({}),row({instanceId:'sl_0000000000000000',status:'active',phase:'failed'})]},
];
const frames=createHash('sha256');
async function invoke(registry){const raw=JSON.stringify({version:1,...registry});frames.update(raw+'\n');await writeFile(file,raw,{mode:0o600});const p=spawnSync(native,['--generated-fixture',root],{env:{PATH:''},encoding:'utf8',timeout:15000,maxBuffer:4*1024*1024});assert.ifError(p.error);return p;}
let complete=false;
try{
 process.env.SERVICE_LASSO_INSTANCE_REGISTRY_PATH=file;
 for(const registry of cases){
  const raw=JSON.stringify({version:1,...registry});await writeFile(file,raw,{mode:0o600});
  const before=await readFile(file);const expected=projectLocalInstances((await readRuntimeInstanceRegistry()).instances);
  const p=await invoke(registry);assert.equal(p.status,0,p.stderr);assert.equal(p.stderr,'');
  const out=JSON.parse(p.stdout);assert.equal(out.generatedFixtureOnly,true);assert.deepEqual(out.rows,expected);assert(!p.stdout.includes(PRIVATE));
  for(const key of ['registryAuthority','liveRegistryReader','processInspection','nativeHttp','connectionSelected'])assert.equal(out[key],false);
  assert.deepEqual(await readFile(file),before);assert.deepEqual((await readdir(root)).sort(),['.generated-instance-registry','.service-lasso']);assert.deepEqual(await readdir(state),['instances.json']);
 }
 let refusals=0;
 for(const phase of ['starting','running','stopping']){const p=await invoke({instances:[row({}),row({phase})]});assert.equal(p.status,2);assert.equal(p.stdout,'');assert.equal(p.stderr,'generated instance fixture unavailable\n');refusals++;}
 const p=await invoke({instances:Array.from({length:4097},()=>null)});assert.equal(p.status,2);assert.equal(p.stdout,'');refusals++;
 const valid=JSON.stringify({version:1,instances:[]});
 const refuse=()=>{const p=spawnSync(native,['--generated-fixture',root],{env:{PATH:''},encoding:'utf8',timeout:5000});assert.ifError(p.error);assert.equal(p.status,2);assert.equal(p.stdout,'');assert.equal(p.stderr,'generated instance fixture unavailable\n');refusals++;};
 for(const raw of ['not JSON',JSON.stringify({version:2,instances:[]}),JSON.stringify({version:1,instances:false}),' '.repeat(4*1024*1024+1)]){await writeFile(file,raw,{mode:0o600});const before=await readFile(file);refuse();assert.deepEqual(await readFile(file),before);}
 await writeFile(file,valid);await chmod(file,0o640);refuse();await chmod(file,0o600);
 await chmod(state,0o750);refuse();await chmod(state,0o700);
 await chmod(root,0o750);refuse();await chmod(root,0o700);
 await chmod(marker,0o640);refuse();await chmod(marker,0o600);
 await writeFile(marker,'wrong');refuse();await writeFile(marker,'service-lasso-instance-registry-fixture.v1\n');
 await writeFile(join(state,'foreign'),'preserve');refuse();assert.equal(await readFile(join(state,'foreign'),'utf8'),'preserve');await rm(join(state,'foreign'));
 await link(file,join(root,'linked'));refuse();await rm(join(root,'linked'));
 await rm(file);await symlink(marker,file);refuse();await rm(file);await writeFile(file,valid,{mode:0o600});
 await rm(file);const fifo=spawnSync('mkfifo',[file],{encoding:'utf8'});assert.equal(fifo.status,0);refuse();await rm(file);await mkdir(file,{mode:0o700});refuse();await rm(file,{recursive:true});await writeFile(file,valid,{mode:0o600});
 await rm(file);await writeFile(join(state,'instances.json.bak'),valid,{mode:0o600});refuse();await rm(join(state,'instances.json.bak'));await writeFile(file,valid,{mode:0o600});
 for(const args of [[],['--generated-fixture',root,'extra'],['--generated-fixture','relative'],['--other',root]]){const p=spawnSync(native,args,{env:{PATH:''},encoding:'utf8',timeout:5000});assert.ifError(p.error);assert.equal(p.status,2);assert.equal(p.stdout,'');assert.equal(p.stderr,'generated instance fixture unavailable\n');refusals++;}
 assert.equal(hash(await readFile(native)),pins.native);assert.equal(hash(await readFile(registryModule)),pins.registry);assert.equal(hash(await readFile(projectionModule)),pins.projection);
 assert.equal(git('rev-parse','HEAD'),revision);assert.equal(git('status','--porcelain'),'');
 console.log(JSON.stringify({sourceRevision:revision,pins,compared:cases.length,refusals,framesSha256:frames.digest('hex'),projectionOnly:true,registryAuthority:false,liveRegistryReader:false,processInspection:false,nativeHttp:false,connectionSelected:false}));complete=true;
}finally{
 if(old===undefined)delete process.env.SERVICE_LASSO_INSTANCE_REGISTRY_PATH;else process.env.SERVICE_LASSO_INSTANCE_REGISTRY_PATH=old;
 if(complete)await rm(root,{recursive:true});else console.error('Retained generated terminal registry fixture',root);
}
