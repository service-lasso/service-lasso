// Generated verified-cache payloads only; no released provider or general exports claim.
import assert from 'node:assert/strict';
import {spawnSync,execFileSync} from 'node:child_process';
import {writeFileSync} from 'node:fs';
import {mkdtemp,mkdir,writeFile,readFile,readdir,rm,symlink} from 'node:fs/promises';
import {join,isAbsolute} from 'node:path';
import {tmpdir} from 'node:os';
import {randomBytes,createHash} from 'node:crypto';
import {fixture} from './http-fixtures.mjs';
const [bin,cli,cliSha,cliSource]=process.argv.slice(2);
assert.ok(process.argv.length===6&&isAbsolute(bin)&&isAbsolute(cli));assert.match(cliSha,/^[a-f0-9]{64}$/);assert.equal(cliSource,'d0837fbeb16937f30cf5c91d7b7fbc34755a592a');
const digest=data=>createHash('sha256').update(data).digest('hex');
const names=['lasso-gateway','lasso-api','lasso-process-custodian','lasso-process-fixture','examples/selected-provider-http'];
const identities=Object.fromEntries(await Promise.all(names.map(async name=>[name,digest(await readFile(join(bin,name)))])));
assert.equal(digest(await readFile(cli)),cliSha);
const root=await mkdtemp(join(tmpdir(),'sl2267-http-')),admin=randomBytes(32).toString('hex'),observer=randomBytes(32).toString('hex');
let owner,origin,passed=false,cliExecutions=0;
const secrets=[root,admin,observer];
async function close(){const held=owner;owner=null;assert.equal(await held.close(),true,'owned gateway shutdown');}
async function call(path,body,status=200,token=admin){
 const response=await fetch(origin+path,{method:body===undefined?'GET':'POST',headers:{'x-service-lasso-admin-token':token,'content-type':'application/json'},...(body===undefined?{}:{body:JSON.stringify(body)}),signal:AbortSignal.timeout(15000)});
 const text=await response.text();assert.equal(response.status,status,path);for(const value of secrets)assert.ok(!text.includes(value),'private response');
 const value=JSON.parse(text);return status===200&&path.startsWith('/api/operator/')?value.data:value;
}
const base='/api/operator/v2/services/consumer/';
async function settle(op){const until=Date.now()+15000;while(['running','queued'].includes(op.status)){assert.ok(Date.now()<until,'operation did not settle');await new Promise(r=>setTimeout(r,15));op=(await call('/api/operator/v2/operations/'+op.operationId)).operation;}return op;}
async function preview(action){const source=await call(base+'lifecycle-availability');return call(base+'preview',{actionId:action,definitionRevision:source.definitionRevision,expectedRevision:source.definitionRevision});}
const execution=(p,key)=>({planId:p.planId,expectedRevision:p.expectedRevision,idempotencyKey:key,confirmationId:p.confirmation.id,confirmationResponse:p.confirmation.phraseKey});
function consuming(action,expected=0,service='consumer',credential=admin){
 const result=spawnSync(cli,['--connections',join(root,'connections.json'),'--profile','native','operator','run',service,action,'--confirm','--wait','--timeout','10','--json'],{env:{PATH:'',HOME:root,XDG_CONFIG_HOME:join(root,'cli-config'),SELECTED_PROVIDER_ADMIN:credential},encoding:'utf8',timeout:20000,maxBuffer:65536});
 assert.ifError(result.error);if(result.status!==expected){writeFileSync(join(root,'cli-failure.json'),JSON.stringify({status:result.status,stdout:result.stdout,stderr:result.stderr}),{mode:0o600});throw new Error('actual source-built CLI action refused: '+action);}
 for(const value of secrets)assert.ok(!result.stdout.includes(value)&&!result.stderr.includes(value),'CLI private output');
 cliExecutions++;if(expected!==0){assert.equal(result.stdout,'');return null;}return JSON.parse(result.stdout);
}
try{
 for(const id of ['@node','@python','@java']){
  const folder=join(root,id.slice(1));await mkdir(folder);
  const initializer=join(bin,'examples/selected-provider-http'),companions=[join(bin,'lasso-process-fixture'),join(bin,'lasso-process-custodian')];
  const absent=spawnSync(initializer,[folder,id,...companions],{encoding:'utf8',timeout:20000,maxBuffer:65536});assert.ifError(absent.error);assert.equal(absent.status,1);assert.deepEqual(await readdir(folder),[]);
  await writeFile(join(folder,'SELECTED-PROVIDER-FIXTURE'),'generated-provider-http-v1\n');
  const unknown=spawnSync(initializer,[folder,'@unselected',...companions],{encoding:'utf8',timeout:20000,maxBuffer:65536});assert.ifError(unknown.error);assert.equal(unknown.status,1);assert.deepEqual(await readdir(folder),['SELECTED-PROVIDER-FIXTURE']);
  await symlink(join(folder,'absent'),join(folder,'workspace'));const redirected=spawnSync(initializer,[folder,id,...companions],{encoding:'utf8',timeout:20000,maxBuffer:65536});assert.ifError(redirected.error);assert.equal(redirected.status,1);assert.deepEqual((await readdir(folder)).sort(),['SELECTED-PROVIDER-FIXTURE','workspace']);await rm(join(folder,'workspace'));
  const init=JSON.parse(execFileSync(join(bin,'examples/selected-provider-http'),[folder,id,join(bin,'lasso-process-fixture'),join(bin,'lasso-process-custodian')],{encoding:'utf8',timeout:20000}));assert.equal(init.generatedVerifiedCache,true);assert.equal(init.releasedDistribution,false);
  const workspace=join(folder,'workspace'),catalog=join(folder,'services'),state=join(workspace,'.service-lasso/native-state/state.json');
  const originalState=await readFile(state);const existing=spawnSync(initializer,[folder,id,...companions],{encoding:'utf8',timeout:20000,maxBuffer:65536});assert.ifError(existing.error);assert.equal(existing.status,1);assert.deepEqual(await readFile(state),originalState);
  const saved=async()=>JSON.parse(await readFile(state)).documents['lifecycle-v1'];
  const startCount=async()=>((await saved()).launches.consumer??0);
  const args=[workspace,catalog,join(bin,'lasso-process-custodian'),join(bin,'lasso-api')];
  const open=async()=>{owner=fixture(join(bin,'lasso-gateway'),args,{PATH:'',HOME:root,TMPDIR:tmpdir(),SERVICE_LASSO_API_TOKEN:admin,LASSO_OBSERVER_TOKEN:observer});origin=await owner.ready;await writeFile(join(root,'connections.json'),JSON.stringify({profiles:{native:{url:origin,authMode:'local-admin',tokenEnv:'SELECTED_PROVIDER_ADMIN'}}}),{mode:0o600});};
  const readyPath=()=>join(workspace,'.service-lasso/native-state/services/run/consumer');
  async function ready(){const root=readyPath();const until=Date.now()+6000;for(;;){const dirs=await readdir(root,{withFileTypes:true}).catch(e=>{if(e.code==='ENOENT')return [];throw e;});for(const entry of dirs.filter(e=>e.isDirectory())){const dir=entry.name;const content=await readFile(join(root,dir,'ready'),'utf8').catch(e=>{if(e.code==='ENOENT')return '';throw e;});if(content==='verified')return;}assert.ok(Date.now()<until,'independent alias child readiness');await new Promise(r=>setTimeout(r,15));}}
  async function clearReady(){for(const entry of await readdir(readyPath(),{withFileTypes:true}))if(entry.isDirectory())await rm(join(readyPath(),entry.name,'ready'),{force:true});}
  await open();
  assert.equal(consuming('service_configure',0,id).operation.status,'succeeded');
  await call(base+'preview',{actionId:'service_start',definitionRevision:'stale',expectedRevision:'stale'},409);
  await call(base+'preview',{},403,observer);consuming('service_start',1,'consumer',observer);
  const before=await startCount();const p=await preview('service_start'),body=execution(p,'provider-'+id.slice(1)+'-start');
  const started=await settle((await call(base+'execute',body)).operation);assert.equal(started.status,'succeeded');await ready();assert.equal(await startCount(),before+1);
  assert.equal((await call('/api/services')).services.find(row=>row.id===id).lifecycle.running,false);
  const stopped=consuming('service_stop');assert.equal(stopped.operation.status,'succeeded');await clearReady();
  await close();await open();
  assert.equal((await call('/api/operator/v2/operations/'+started.operationId)).operation.status,'succeeded');
  assert.equal((await call(base+'execute',body)).operation.operationId,started.operationId);assert.equal(await startCount(),before+1);
  const repeated=consuming('service_start');assert.equal(repeated.operation.status,'succeeded');await ready();assert.equal(await startCount(),before+2);
  assert.equal(consuming('service_stop').operation.status,'succeeded');await clearReady();
  const cache=join(workspace,'.service-lasso/native-state/services/artifacts'),entries=(await readdir(cache,{withFileTypes:true})).filter(e=>e.isDirectory()).map(e=>e.name);assert.equal(entries.length,1);
  const receiptPath=join(cache,entries[0],'receipt.json'),receiptBytes=await readFile(receiptPath),receipt=JSON.parse(receiptBytes),payload=receipt.command,payloadBytes=await readFile(payload);
  const failures=[];
  for(const fault of ['receipt','payload']){
   if(fault==='receipt'){const bad=structuredClone(receipt);bad.selection.service_id='@unselected';await writeFile(receiptPath,JSON.stringify(bad));}else await writeFile(payload,'changed payload');
   const p=await preview('service_start'),body=execution(p,'provider-'+id.slice(1)+'-'+fault);
   const failed=await settle((await call(base+'execute',body)).operation);assert.equal(failed.status,'failed');failures.push({operation:failed.operationId,body});assert.equal(await startCount(),before+2);
   assert.equal((await call('/api/services')).services.find(row=>row.id==='consumer').lifecycle.running,false);
   await writeFile(receiptPath,receiptBytes);await writeFile(payload,payloadBytes);
   assert.equal((await call('/api/operator/v2/operations/'+failed.operationId)).operation.status,'failed');
   assert.equal((await call(base+'execute',body)).operation.operationId,failed.operationId);assert.equal(await startCount(),before+2);
  }
  await close();await open();for(const failed of failures){assert.equal((await call('/api/operator/v2/operations/'+failed.operation)).operation.status,'failed');assert.equal((await call(base+'execute',failed.body)).operation.operationId,failed.operation);}assert.equal(await startCount(),before+2);await close();
 }
 for(const [name,pin] of Object.entries(identities))assert.equal(digest(await readFile(join(bin,name))),pin);
 assert.equal(digest(await readFile(cli)),cliSha);passed=true;
 console.log(JSON.stringify({ok:true,scope:'generated-selected-provider-http',providers:3,guardedStarts:3,actualCliExecutions:cliExecutions,actualCliSuccesses:12,actualCliRefusals:3,cliSource,fixtureAdmissionRefusals:12,cliSha256:cliSha,candidates:identities,readReplayReopen:true,independentAliasChild:true,observerAndStaleRefusals:true,receiptAndPayloadRefusals:6,noProviderDaemon:true,releasedDistribution:false,generalExports:false,composedTransport:false}));
}finally{if(owner)await close();if(passed)await rm(root,{recursive:true,force:true});else console.error('Retained selected-provider proof',root);}
