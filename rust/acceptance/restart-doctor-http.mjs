// #2440: exclusive generated native workspace; no imported/live service authority.
import assert from 'node:assert/strict';
import {spawnSync,execFileSync} from 'node:child_process';
import {mkdtemp,mkdir,writeFile,readFile,rm} from 'node:fs/promises';
import {join,isAbsolute} from 'node:path';
import {tmpdir} from 'node:os';
import {randomBytes,createHash} from 'node:crypto';
import {fixture} from './http-fixtures.mjs';
const bin=process.argv[2],nativeOnly=process.argv[3]==='--native-only';assert.ok(isAbsolute(bin)&&process.argv.length===(nativeOnly?4:3));
if(!nativeOnly)assert.ok(process.env.RESTART_RUST_PREVIEW_PROBE&&process.env.RESTART_CLI_PREVIEW_PROBE,'actual pinned clients required');
const root=await mkdtemp(join(tmpdir(),'sl2440-http-')),workspace=join(root,'workspace'),catalog=join(root,'catalog');
const token=()=>randomBytes(32).toString('hex'),admin=token(),observer=token();
const program=join(root,'generated-program');
const generated=join(root,'generated.rs');
const source=(await readFile(new URL('../core/tests/fixtures/doctor_program.rs',import.meta.url),'utf8')).replace('.open("invocations")','.open(if mode == "gate" { "doctor-invocations" } else { "main-invocations" })');
assert.ok(source.includes('"success" => (),'));
await writeFile(generated,source.replace('"success" => (),','"gate" => { while !std::path::Path::new("continue").exists() { thread::sleep(Duration::from_millis(10)); } },\n        "success" => (),'));
execFileSync(process.env.RUSTC??'rustc',['--edition=2024',generated,'-o',program]);
await writeFile(join(root,'UPDATE-HTTP-FIXTURE'),'generated-update-http-v1\n');
execFileSync(join(bin,'examples/update-http-fixture'),[workspace]);
await mkdir(join(catalog,'api'),{recursive:true});
await writeFile(join(catalog,'api/service.json'),JSON.stringify({id:'api',name:'Generated restart',description:'Owned restart Doctor proof',executable:program,args:['sleep'],doctor:{enabled:true,steps:[{name:'preflight',command:program,args:['gate'],timeoutSeconds:5,failurePolicy:'block'}]}}));
const args=[workspace,catalog,join(bin,'lasso-process-custodian'),join(bin,'lasso-api')];
const env={PATH:'',TMPDIR:tmpdir(),HOME:root,SERVICE_LASSO_API_TOKEN:admin,LASSO_OBSERVER_TOKEN:observer};
await writeFile(join(catalog,'api/continue'),'owned fixture gate');
await mkdir(join(catalog,'other'));await writeFile(join(catalog,'other/service.json'),JSON.stringify({id:'other',name:'Other Doctor target',description:'Generated cross-target refusal',executable:program,args:['sleep'],doctor:{enabled:true,steps:[{name:'preflight',command:program,args:['gate'],timeoutSeconds:5,failurePolicy:'block'}]}}));await writeFile(join(catalog,'other/continue'),'owned fixture gate');
await mkdir(join(catalog,'plain'));await writeFile(join(catalog,'plain/service.json'),JSON.stringify({id:'plain',name:'Plain native regression',executable:program,args:['sleep']}));
let owner,origin,passed=false;
const secrets=[admin,observer];
const base='/api/operator/v2/services/api/';
const count=async()=>((await readFile(join(catalog,'api/doctor-invocations'),'utf8').catch(e=>{if(e.code==='ENOENT')return '';throw e;})).match(/effect\n/g)??[]).length;
async function open(){owner=fixture(join(bin,'lasso-gateway'),args,env);origin=await owner.ready;}
async function close(){const current=owner;owner=null;assert.equal(await current.close(),true);}
async function call(path,body,status=200,credential=admin){
 const response=await fetch(origin+path,{method:body===undefined?'GET':'POST',headers:{...(credential?{'x-service-lasso-admin-token':credential}:{}),'content-type':'application/json'},...(body===undefined?{}:{body:JSON.stringify(body)}),signal:AbortSignal.timeout(15000)});
 const text=await response.text();assert.equal(response.status,status,path+' '+text);
 for(const secret of [...secrets,root,'PRIVATE'])assert.ok(!text.includes(secret),'protected response');
 if(path.startsWith('/api/operator/'))assert.equal(response.headers.get('cache-control'),'no-store');
 const result=JSON.parse(text);return status===200&&path.startsWith('/api/operator/')?result.data:result;
}
const execution=(p,key)=>({planId:p.planId,expectedRevision:p.expectedRevision,idempotencyKey:key,confirmationId:p.confirmation.id,confirmationResponse:p.confirmation.phraseKey});
async function settle(operation){let current=operation;const deadline=Date.now()+10000;while(current.status==='running'||current.status==='queued'){assert.ok(Date.now()<deadline);await new Promise(r=>setTimeout(r,15));current=(await call('/api/operator/v2/operations/'+current.operationId)).operation;}return current;}
try{
 await open();
 const unconfigured=await call(base+'lifecycle-availability');assert.equal(unconfigured.capabilities.find(c=>c.id==='service_restart').availability.available,false);assert.equal(unconfigured.mutationBindings.find(c=>c.actionId==='service_restart').expectedRevision,null);
 await call('/api/services/plain/config',{confirm:true});await call('/api/services/plain/start',{confirm:true});
 const originalPlain=JSON.parse(await readFile(join(workspace,'.service-lasso/native-state/state.json'))).documents['lifecycle-v1'].owners.plain;
 const plainBase='/api/operator/v2/services/plain/',plainSource=await call(plainBase+'lifecycle-availability');
 const plainPlan=await call(plainBase+'preview',{actionId:'service_restart',definitionRevision:plainSource.definitionRevision,expectedRevision:plainSource.definitionRevision});
 assert.ok(!plainPlan.planId.startsWith('restart-doctor-plan-'));
 const plainOperation=await settle((await call(plainBase+'execute',execution(plainPlan,'plain-restart-regression'))).operation);assert.equal(plainOperation.status,'succeeded');
 const plainSaved=JSON.parse(await readFile(join(workspace,'.service-lasso/native-state/state.json'))).documents['lifecycle-v1'];assert.equal(plainSaved.launches.plain,2);assert.notEqual(plainSaved.owners.plain,originalPlain);
 await call('/api/services/plain/stop',{confirm:true});
 await call('/api/services/api/config',{confirm:true});await call('/api/services/other/config',{confirm:true});assert.equal(await count(),0);
 await call('/api/services/api/start',{confirm:true},409);assert.equal(await count(),0);
 let actualClients=false;
 const rust=process.env.RESTART_RUST_PREVIEW_PROBE,cli=process.env.RESTART_CLI_PREVIEW_PROBE;
 if(rust||cli){
   assert.ok(rust&&cli&&isAbsolute(rust)&&isAbsolute(cli));
   const connections=join(root,'client-connections.json');await writeFile(connections,JSON.stringify({profiles:{native:{url:origin,authMode:'local-admin',tokenEnv:'RESTART_TEST_ADMIN'}}}),{mode:0o600});
   const rustPin=process.env.RESTART_RUST_PREVIEW_SHA256??'7c16c779419da5f3deca59f3ee138d9065ceeaa1eeea6f16a7dbdcaaad00971c';
   const cliPin=process.env.RESTART_CLI_PREVIEW_SHA256??'2620fc4511609ce3fc27776f0fb3b0262b74c5fb8ae18e7c03fe2d4f90fdede0';
   for(const pin of [rustPin,cliPin])assert.match(pin,/^[a-f0-9]{64}$/);
   if(process.env.RESTART_RUST_PREVIEW_SHA256)assert.equal(process.env.RESTART_RUST_CLIENT_SOURCE,'01723902247e449561c7e488fa9243c240c1b5b1');
   if(process.env.RESTART_CLI_PREVIEW_SHA256)assert.equal(process.env.RESTART_CLI_CLIENT_SOURCE,'d0837fbeb16937f30cf5c91d7b7fbc34755a592a');
   for(const [path,pin] of [[rust,rustPin],[cli,cliPin]]){
     assert.equal(createHash('sha256').update(await readFile(path)).digest('hex'),pin);
     const args=path===rust?[]:['--connections',connections,'--profile','native','operator','preview','api','service_restart','--json'];
     const result=spawnSync(path,args,{env:{PATH:'',HOME:root,XDG_CONFIG_HOME:join(root,'client-config'),RESTART_TEST_ORIGIN:origin,RESTART_TEST_ADMIN:admin},encoding:'utf8',timeout:20000,maxBuffer:65536});
     if(result.status!==0)await writeFile(join(root,'client-failure.json'),JSON.stringify({client:path===rust?'rust':'cli',status:result.status,stderr:result.stderr,stdout:result.stdout}),{mode:0o600});
     assert.equal(result.status,0,'actual pinned '+(path===rust?'Rust':'CLI')+' client preview refused');
     for(const secret of secrets)assert.ok(!result.stdout.includes(secret)&&!result.stderr.includes(secret));
     assert.equal(createHash('sha256').update(await readFile(path)).digest('hex'),pin);
   }
   actualClients=true;
 }
 const source=await call(base+'lifecycle-availability');
 const body={actionId:'service_restart',definitionRevision:source.definitionRevision,expectedRevision:source.definitionRevision};
 await call(base+'preview',body,403,observer);
 await call(base+'preview',{...body,input:{command:'PRIVATE'}},400);
 let firstBody,first,firstPlan,priorPid;
 for(let n=0;n<2;n++){
  const plan=await call(base+'preview',{...body,input:{}});assert.deepEqual(plan.effects,['restart_runtime']);assert.match(plan.confirmation.phraseKey,/^confirm service-restart [a-f0-9]{32}$/);
  const execute=execution(plan,'restart-'+n);
  if(n===1){
   const statePath=join(workspace,'.service-lasso/native-state/state.json'),before=await readFile(statePath);
   await call('/api/operator/v2/services/other/execute',execute,409);
   assert.deepEqual(await readFile(statePath),before,'cross-target refusal changed durable state');
   const saved=JSON.parse(before).documents['lifecycle-v1'];assert.equal(saved.owners.api,priorPid);assert.equal(saved.launches.api,1);assert.equal(saved.owners.other,undefined);
   assert.equal(await count(),1);await assert.rejects(readFile(join(catalog,'other/doctor-invocations')),{code:'ENOENT'});
   assert.equal((await call('/api/services')).services.find(s=>s.id==='api').lifecycle.running,true);
  }
  await call(base+'execute',{...execute,confirmationResponse:'wrong'},409);
  const operation=(await call(base+'execute',execute)).operation;assert.equal(operation.cancellationSupported,false);
  const result=await settle(operation);assert.equal(result.status,'succeeded');assert.equal(await count(),n+1);
  const saved=JSON.parse(await readFile(join(workspace,'.service-lasso/native-state/state.json'))).documents['lifecycle-v1'];assert.equal(saved.launches.api,n+1);assert.ok(Number.isSafeInteger(saved.owners.api)&&saved.owners.api>0);if(priorPid)assert.notEqual(saved.owners.api,priorPid);priorPid=saved.owners.api;
  await call('/api/operator/v2/operations/'+operation.operationId,undefined,403,observer);
  await call('/api/operator/v2/operations/'+operation.operationId+'/cancel',{},409);
  const replay=(await call(base+'execute',execute)).operation;assert.equal(replay.operationId,result.operationId);assert.equal(replay.status,'succeeded');assert.equal(await count(),n+1);
  if(n===0){firstBody=execute;first=result;firstPlan=plan;}
 }
 const login=async()=>{const value=await call('/api/runtime/auth/local',{method:'token',token:admin},200,null);secrets.push(value.session.token);return value.session.token;};
 const actor=await login(),peer=await login();
 const plan=await call(base+'preview',body,200,actor), execute=execution(plan,'browser-restart');
 await call(base+'execute',execute,409,peer);await call(base+'execute',execute,409,admin);
 await rm(join(catalog,'api/continue'));
 const browserOperation=(await call(base+'execute',execute,200,actor)).operation;
 const wait=Date.now()+5000;while(await count()!==3){assert.ok(Date.now()<wait,'real owned Doctor did not start');await new Promise(r=>setTimeout(r,10));}
 await call('/api/operator/v2/operations/'+browserOperation.operationId,undefined,404,peer);
 await call('/api/operator/v2/operations/'+browserOperation.operationId,undefined,404,admin);
 await call('/api/operator/v2/operations/'+browserOperation.operationId,undefined,200,actor);
 await call('/api/runtime/auth/logout',{},200,actor);
 await call('/api/operator/v2/operations/'+browserOperation.operationId,undefined,401,actor);
 let row;do{assert.ok(Date.now()<wait,'revoked restart did not settle');await new Promise(r=>setTimeout(r,15));const state=JSON.parse(await readFile(join(workspace,'.service-lasso/native-state/state.json')));row=Object.values(state.documents['restart-doctor-v1']).find(r=>r.claim.operationId===browserOperation.operationId);}while(row.phase!=='cancelled');
 const status=await call('/api/services');assert.equal(status.services.find(s=>s.id==='api').lifecycle.running,true);
 const retained=JSON.parse(await readFile(join(workspace,'.service-lasso/native-state/state.json'))).documents['lifecycle-v1'];assert.equal(retained.owners.api,priorPid);assert.equal(retained.launches.api,2);
 await close();await open();
 const read=(await call('/api/operator/v2/operations/'+first.operationId)).operation;assert.equal(read.status,'succeeded');
 const replay=(await call(base+'execute',firstBody)).operation;assert.equal(replay.operationId,first.operationId);assert.equal(await count(),3);
 const shutdownSource=await call(base+'lifecycle-availability');
 const shutdownPlan=await call(base+'preview',{actionId:'service_restart',definitionRevision:shutdownSource.definitionRevision,expectedRevision:shutdownSource.definitionRevision});
 const shutdownBody=execution(shutdownPlan,'native-control-owned-restart');
 const shutdownOperation=(await call(base+'execute',shutdownBody)).operation;
 const shutdownWait=Date.now()+5000;while(await count()!==4){assert.ok(Date.now()<shutdownWait);await new Promise(r=>setTimeout(r,10));}
 const instance=(await call('/api/runtime/instance')).nativeBinding;
 const shutdownConfirmation={confirm:true,instanceId:instance.instanceId,workspaceId:instance.workspaceId,servicesId:instance.servicesId};
 await call('/api/runtime/actions/shutdown',shutdownConfirmation,403,observer);
 await call('/api/runtime/actions/shutdown',{...shutdownConfirmation,confirm:false},409);
 await call('/api/runtime/actions/shutdown',shutdownConfirmation,409);
 await close();
 const shutdownState=JSON.parse(await readFile(join(workspace,'.service-lasso/native-state/state.json')));
 const stoppedParent=Object.values(shutdownState.documents['restart-doctor-v1']).find(r=>r.claim.operationId===shutdownOperation.operationId);
 assert.equal(stoppedParent.phase,'cancelled');assert.equal(shutdownState.documents['lifecycle-v1'].launches.api,2);assert.equal(await count(),4);
 await open();assert.equal((await call('/api/operator/v2/operations/'+shutdownOperation.operationId)).operation.status,'cancelled');assert.equal((await call(base+'execute',shutdownBody)).operation.operationId,shutdownOperation.operationId);assert.equal(await count(),4);
 const idleInstance=(await call('/api/runtime/instance')).nativeBinding;
 await call('/api/runtime/actions/shutdown',{confirm:true,instanceId:idleInstance.instanceId,workspaceId:idleInstance.workspaceId,servicesId:idleInstance.servicesId},202);await close();
 const refWorkspace=join(root,'reference-workspace'),refCatalog=join(root,'reference-catalog');
 await mkdir(refWorkspace,{mode:0o700});await mkdir(join(refCatalog,'api'),{recursive:true});
 await writeFile(join(refCatalog,'api/service.json'),await readFile(join(catalog,'api/service.json')));await writeFile(join(refCatalog,'api/continue'),'owned reference gate');
 owner=fixture(process.execPath,[new URL('./http-reference.mjs',import.meta.url).pathname,refWorkspace,refCatalog],{...process.env,HOME:root,USERPROFILE:root,SERVICE_LASSO_WORKSPACE_ROOT:refWorkspace,SERVICE_LASSO_LOCAL_ADMIN_TOKEN:admin,SERVICE_LASSO_INSTANCE_REGISTRY_PATH:join(root,'reference-instances.json'),SERVICE_LASSO_HOST_PORT_REGISTRY_PATH:join(root,'reference-ports.json')});origin=await owner.ready;
 const refCall=async(path,body)=>{const response=await fetch(origin+path,{method:body===undefined?'GET':'POST',headers:{'x-service-lasso-admin-token':admin,'content-type':'application/json'},...(body===undefined?{}:{body:JSON.stringify(body)}),signal:AbortSignal.timeout(15000)});assert.equal(response.status,200,'reference '+path);const text=await response.text();for(const value of secrets)assert.ok(!text.includes(value));const parsed=JSON.parse(text);return parsed.data??parsed;};
 const normalizedPlan=plan=>{const copy=structuredClone(plan);for(const key of ['planId','definitionRevision','expectedRevision','generation','modelEpoch','expiresAt'])delete copy[key];copy.confirmation={required:copy.confirmation.required};return copy;};
 const normalizedOperation=op=>{const copy=structuredClone(op);for(const key of ['operationId','correlationId','createdAt','updatedAt','expiresAt'])delete copy[key];return copy;};
 try{
   await refCall('/api/services/api/install',{confirm:true});await refCall('/api/services/api/config',{confirm:true});
   const referenceSource=await refCall(base+'lifecycle-availability');
   for(let n=0;n<2;n++){
      const p=await refCall(base+'preview',{actionId:'service_restart',definitionRevision:referenceSource.definitionRevision,expectedRevision:referenceSource.definitionRevision});
      assert.deepEqual(normalizedPlan(p),normalizedPlan(firstPlan));
      const body=execution(p,'reference-restart-'+n);let op=(await refCall(base+'execute',body)).operation;
      const end=Date.now()+10000;while(!op.outcome){assert.ok(Date.now()<end);await new Promise(r=>setTimeout(r,15));op=(await refCall('/api/operator/v2/operations/'+op.operationId)).operation;}
      assert.deepEqual(normalizedOperation(op),normalizedOperation(first));
      assert.equal((await refCall(base+'execute',body)).operation.operationId,op.operationId);
      assert.equal((await readFile(join(refCatalog,'api/doctor-invocations'),'utf8')).trim().split('\n').length,n+1);assert.equal((await readFile(join(refCatalog,'api/main-invocations'),'utf8')).trim().split('\n').length,n+1);
   }
 }finally{try{await refCall('/api/services/api/stop',{confirm:true});}finally{await close();}}
 passed=true;
 console.log(JSON.stringify({nativeRestart:true,plainRestartPreserved:true,initialStopped:true,liveReplacement:true,readReplayReopen:true,doctorInvocations:4,sessionRevocation:true,crossTargetRefused:true,nativeShutdownSettled:true,ordinaryStartRefused:true,publicCancellationAvailable:false,referenceCompared:true,actualClients,brokerLossVerified:false}));
}finally{if(owner)await close();if(passed)await rm(root,{recursive:true,force:true});else console.error('Retained private restart proof',root);}
