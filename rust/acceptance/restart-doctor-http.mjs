// #2440: exclusive generated native workspace; no imported/live service authority.
import assert from 'node:assert/strict';
import {spawnSync,execFileSync} from 'node:child_process';
import {mkdtemp,mkdir,writeFile,readFile,rm} from 'node:fs/promises';
import {join,isAbsolute} from 'node:path';
import {tmpdir} from 'node:os';
import {randomBytes,createHash} from 'node:crypto';
import {fixture} from './http-fixtures.mjs';
const bin=process.argv[2];assert.ok(isAbsolute(bin));
const root=await mkdtemp(join(tmpdir(),'sl2440-http-')),workspace=join(root,'workspace'),catalog=join(root,'catalog');
const token=()=>randomBytes(32).toString('hex'),admin=token(),observer=token();
const program=join(root,'generated-program');
const generated=join(root,'generated.rs');
const source=await readFile(new URL('../core/tests/fixtures/doctor_program.rs',import.meta.url),'utf8');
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
let owner,origin,passed=false;
const secrets=[admin,observer];
const base='/api/operator/v2/services/api/';
const count=async()=>((await readFile(join(catalog,'api/invocations'),'utf8').catch(e=>{if(e.code==='ENOENT')return '';throw e;})).match(/effect\n/g)??[]).length;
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
 await open();await call('/api/services/api/config',{confirm:true});assert.equal(await count(),0);
 await call('/api/services/api/start',{confirm:true},409);assert.equal(await count(),0);
 let actualClients=false;
 const rust=process.env.RESTART_RUST_PREVIEW_PROBE,cli=process.env.RESTART_CLI_PREVIEW_PROBE;
 if(rust||cli){
   assert.ok(rust&&cli&&isAbsolute(rust)&&isAbsolute(cli));
   const connections=join(root,'client-connections.json');await writeFile(connections,JSON.stringify({profiles:{native:{url:origin,authMode:'local-admin',tokenEnv:'RESTART_TEST_ADMIN'}}}),{mode:0o600});
   for(const [path,pin] of [[rust,'7c16c779419da5f3deca59f3ee138d9065ceeaa1eeea6f16a7dbdcaaad00971c'],[cli,'2620fc4511609ce3fc27776f0fb3b0262b74c5fb8ae18e7c03fe2d4f90fdede0']]){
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
 let firstBody,first;
 for(let n=0;n<2;n++){
  const plan=await call(base+'preview',{...body,input:{}});assert.deepEqual(plan.effects,['restart_runtime']);assert.match(plan.confirmation.phraseKey,/^confirm service-restart [a-f0-9]{32}$/);
  const execute=execution(plan,'restart-'+n);
  await call(base+'execute',{...execute,confirmationResponse:'wrong'},409);
  const operation=(await call(base+'execute',execute)).operation;assert.equal(operation.cancellationSupported,false);
  const result=await settle(operation);assert.equal(result.status,'succeeded');assert.equal(await count(),n+1);
  await call('/api/operator/v2/operations/'+operation.operationId,undefined,403,observer);
  await call('/api/operator/v2/operations/'+operation.operationId+'/cancel',{},409);
  const replay=(await call(base+'execute',execute)).operation;assert.equal(replay.operationId,result.operationId);assert.equal(replay.status,'succeeded');assert.equal(await count(),n+1);
  if(n===0){firstBody=execute;first=result;}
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
 await close();await open();
 const read=(await call('/api/operator/v2/operations/'+first.operationId)).operation;assert.equal(read.status,'succeeded');
 const replay=(await call(base+'execute',firstBody)).operation;assert.equal(replay.operationId,first.operationId);assert.equal(await count(),3);
 await close();passed=true;
 console.log(JSON.stringify({nativeRestart:true,initialStopped:true,liveReplacement:true,readReplayReopen:true,doctorInvocations:3,sessionRevocation:true,ordinaryStartRefused:true,publicCancellationAvailable:false,referenceCompared:false,actualClients,brokerLossVerified:false}));
}finally{if(owner)await close();if(passed)await rm(root,{recursive:true,force:true});else console.error('Retained private restart proof',root);}
