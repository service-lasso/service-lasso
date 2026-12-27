// Actual native fleet HTTP, durable runtime operations and recovery metadata.
import assert from 'node:assert/strict';
import {execFileSync,spawnSync} from 'node:child_process';
import {mkdtemp,mkdir,writeFile,rm,readFile,copyFile} from 'node:fs/promises';
import {join,isAbsolute} from 'node:path';
import {tmpdir} from 'node:os';
import {randomBytes,createHash} from 'node:crypto';
import {fixture} from './http-fixtures.mjs';
import {fileURLToPath} from 'node:url';
const bin=process.argv[2];assert.ok(bin && isAbsolute(bin));
const nativeOnly=process.argv[3]==='--native-only';
assert.ok(nativeOnly || process.env.FLEET_RUST_CLIENT_PROBE,'actual Rust client probe required (or explicitly scoped --native-only)');
const root=await mkdtemp(join(tmpdir(),'lasso-fleet-'));
const work=join(root,'workspace'),catalog=join(root,'catalog');
const token=()=>randomBytes(32).toString('hex');
const admin=token(),observer=token(),sentinel=token();
for(const key of Object.keys(process.env))if(/^(SERVICE_LASSO_|LASSO_)/.test(key))delete process.env[key];
for(const key of ['HOME','USERPROFILE','XDG_CONFIG_HOME','XDG_STATE_HOME'])process.env[key]=root;
process.env.SERVICE_LASSO_INSTANCE_REGISTRY_PATH=join(root,'instances.json');
process.env.SERVICE_LASSO_HOST_PORT_REGISTRY_PATH=join(root,'ports.json');
let owner,origin,reference,referenceOrigin,passed=false;
const witnessed=[],goPreviews=new Set();
async function request(path,body,status=200,credential=admin,target=origin){
  const response=await fetch(target+path,{method:body===undefined?'GET':'POST',headers:{...(credential?{'x-service-lasso-admin-token':credential}:{}),'content-type':'application/json'},...(body===undefined?{}:{body:JSON.stringify(body)}),signal:AbortSignal.timeout(40000)});
  const text=await response.text();assert.equal(response.status,status,path+' '+text);
  // Native responses have the strict privacy obligation; the legacy reference
  // lifecycle route returns its historical service detail outside this contract.
  if(target===origin || path.startsWith('/api/operator/v2/'))for(const secret of [root,admin,observer,sentinel])assert.ok(!text.includes(secret),'private material in response');
  const result=JSON.parse(text);
  if(status===200 && path.startsWith('/api/operator/v2/')){
    assert.deepEqual(Object.keys(result).sort(),['contractVersion','data','generatedAt','requestId']);
    assert.equal(result.contractVersion,'service-lasso-operator.v2');
    assert.equal(new Date(result.generatedAt).toISOString(),result.generatedAt);
    return result.data;
  }
  return result;
}
const availability=()=>request('/api/operator/v2/runtime/availability?actions=extended');
const ref=(path,body,status=200)=>request(path,body,status,null,referenceOrigin);
function normalizedAvailability(data){
  const result=structuredClone(data);
  for(const binding of result.mutationBindings){assert.ok(binding.expectedRevision===null || binding.expectedRevision===result.runtimeRevision);if(binding.expectedRevision)binding.expectedRevision='issued';}
  delete result.runtimeRevision;delete result.generation;delete result.modelEpoch;return result;
}
function phrase(plan){const prefix='confirm '+plan.actionId.replaceAll('_','-')+' ';assert.ok(plan.confirmation.phraseKey.startsWith(prefix));assert.match(plan.confirmation.phraseKey.slice(prefix.length),/^[a-f0-9]{32}$/);}
async function compareAvailability(){
  const native=normalizedAvailability(await availability()),reference=normalizedAvailability(await ref('/api/operator/v2/runtime/availability?actions=extended'));
  const row=native.capabilities.find(c=>c.id==='runtime_reload');
  if(row.availability.reasonCode==='no_mutation_required'){
    const legacy=reference.capabilities.find(c=>c.id==='runtime_reload');assert.equal(legacy.availability.available,true);
    const current=await ref('/api/operator/v2/runtime/availability?actions=extended');
    const empty=await ref('/api/operator/v2/runtime/preview',{actionId:'runtime_reload',expectedRevision:current.runtimeRevision});assert.deepEqual(empty.targets,[]);phrase(empty);
    legacy.availability=structuredClone(row.availability);
    reference.mutationBindings[reference.mutationBindings.findIndex(b=>b.actionId==='runtime_reload')]=structuredClone(native.mutationBindings.find(b=>b.actionId==='runtime_reload'));
    const note='reference advertises empty reload; native refuses a grant required to have nonempty targets by unchanged Go';if(!witnessed.includes(note))witnessed.push(note);
  }
  assert.deepEqual(native,reference);
}
async function referenceAction(actionId,extra={}){
  const current=await ref('/api/operator/v2/runtime/availability?actions=extended');
  const plan=await ref('/api/operator/v2/runtime/preview',{actionId,expectedRevision:current.runtimeRevision,...extra});
  phrase(plan);
  const submitted=await ref('/api/operator/v2/runtime/execute',execution(plan));
  let operation=submitted.operation;const end=Date.now()+20000;
  while(['queued','running'].includes(operation.status)){
    assert.ok(Date.now()<end,'reference operation deadline');await new Promise(resolve=>setTimeout(resolve,30));
    operation=(await ref('/api/operator/v2/operations/'+operation.operationId)).operation;
  }
  assert.equal(operation.status,'succeeded');return plan;
}
const services=async()=>new Map((await request('/api/services')).services.map(s=>[s.id,s]));
async function goPreview(actionId,extra){
  const overlay=process.env.FLEET_GO_PREVIEW_OVERLAY;if(!overlay)return;
  const source=process.env.FLEET_GO_PREVIEW_SOURCE,reference=process.env.FLEET_GO_REFERENCE_ROOT;
  assert.ok(isAbsolute(overlay)&&isAbsolute(source)&&isAbsolute(reference));
  assert.equal(createHash('sha256').update(await readFile(source)).digest('hex'),'e743657668fdf2068eee938a6166ee9240d97de0a91f79e0f2e3dc5e3728d38a');
  const path=join(root,'go-preview-'+token()+'.json');
  const proof=spawnSync(process.env.FLEET_GO_BINARY??'go',['test','-overlay',overlay,'./internal/api','-run','^TestReference374NativeFleetPreview$','-count=1'],{cwd:reference,env:{...process.env,...(process.env.FLEET_GO_CACHE?{GOCACHE:process.env.FLEET_GO_CACHE}:{}),SL_TUI374_ORIGIN:origin,SL_TUI374_ADMIN:admin,SL_TUI374_ACTION:actionId,SL_TUI374_AUTOSTART:String(extra.autostart),SL_TUI374_RESULT:path},timeout:90000,maxBuffer:16384});
  assert.equal(proof.status,0,'actual unchanged Go preview admission');assert.deepEqual(JSON.parse(await readFile(path,'utf8')),{actionId,unchangedGoPreview:true});
  goPreviews.add(actionId);
  const note='actual unchanged Go previews admit all four canonical runtime actions';if(goPreviews.size===4&&!witnessed.includes(note))witnessed.push(note);
}
async function preview(actionId,extra={}){
  const source=await availability();
  const plan=await request('/api/operator/v2/runtime/preview',{actionId,expectedRevision:source.runtimeRevision,...extra});phrase(plan);await goPreview(actionId,extra);return plan;
}
function execution(plan){return {actionId:plan.actionId,planId:plan.planId,expectedRevision:plan.expectedRevision,idempotencyKey:token(),confirmationId:plan.confirmation.id,confirmationResponse:plan.confirmation.phraseKey};}
async function execute(plan){
  const args=execution(plan);
  const submission=await request('/api/operator/v2/runtime/execute',args);
  assert.equal(submission.kind,'accepted');assert.equal(submission.operation.scope,'runtime');
  assert.deepEqual(submission.operation.targets,plan.targets);assert.equal(submission.operation.status,'succeeded');
  assert.ok(!Object.hasOwn(submission.operation,'serviceId'));
  const read=await request('/api/operator/v2/operations/'+submission.operation.operationId);
  assert.deepEqual(read.operation,submission.operation);
  const replay=await request('/api/operator/v2/runtime/execute',args);
  assert.deepEqual(replay,submission);
  await request('/api/operator/v2/runtime/execute',{...args,actionId:plan.actionId==='runtime_reload'?'runtime_stop_all':'runtime_reload'},409);
  witnessed.push(plan.actionId);
  return {args,submission};
}
const env={PATH:'',SERVICE_LASSO_API_TOKEN:admin,LASSO_OBSERVER_TOKEN:observer};
async function open(worker=join(bin,'lasso-api')){owner=fixture(join(bin,'lasso-gateway'),[work,catalog,join(bin,'lasso-process-custodian'),worker],env);origin=await owner.ready;}
try{
  await writeFile(join(root,'UPDATE-HTTP-FIXTURE'),'generated-update-http-v1\n');
  execFileSync(join(bin,'examples/update-http-fixture'),[work],{stdio:'inherit'});
  for(const [id,deps]of [['db',[]],['api',['db']],['disabled',[]]]){
    await mkdir(join(catalog,id),{recursive:true});
    await writeFile(join(catalog,id,'service.json'),JSON.stringify({id,name:id,description:'Generated fleet proof service',version:'1',depend_on:deps,enabled:id!=='disabled',executable:join(bin,'lasso-process-fixture'),args:['sleep'],env:{PRIVATE_VALUE:sentinel}}));
  }
  await writeFile(join(root,'FLEET-REFERENCE'),'generated-fleet-reference-v1\n');
  reference=fixture(process.execPath,[fileURLToPath(new URL('./fleet-reference.mjs',import.meta.url)),join(root,'reference'),catalog],process.env);
  referenceOrigin=await reference.ready;
  await open();
  const old=await request('/api/operator/v2/runtime/availability');
  assert.equal(old.capabilities.length,2);assert.ok(!Object.hasOwn(old,'startup'));
  const source=await availability();assert.equal(source.capabilities.length,4);assert.equal(source.startup.autostart,false);
  assert.deepEqual(normalizedAvailability(old),normalizedAvailability(await ref('/api/operator/v2/runtime/availability')));
  await compareAvailability();
  assert.equal(source.mutationBindings.find(b=>b.actionId==='runtime_reload').expectedRevision,null);
  await request('/api/operator/v2/runtime/preview',{actionId:'runtime_reload',expectedRevision:source.runtimeRevision},422);
  assert.equal((await availability()).generation,source.generation);
  const initialRecovery=await request('/api/operator/v2/services/api/recovery?limit=25');
  const referenceRecovery=await ref('/api/operator/v2/services/api/recovery?limit=25');
  assert.deepEqual(initialRecovery.doctor,referenceRecovery.doctor);
  assert.deepEqual(initialRecovery.history.rows,referenceRecovery.history.rows);
  assert.equal(source.mutationBindings.find(b=>b.actionId==='runtime_stop_all').expectedRevision,null);
  await request('/api/operator/v2/runtime/availability',undefined,401,null);
  const denied=await request('/api/operator/v2/runtime/availability?actions=extended',undefined,200,observer);
  assert.ok(denied.mutationBindings.every(b=>b.expectedRevision===null && b.availability.reasonCode==='permission_denied'));
  for(const query of ['actions=invalid','actions=extended&actions=extended','unknown=true'])await request('/api/operator/v2/runtime/availability?'+query,undefined,400);
  await request('/api/operator/v2/runtime/preview',{actionId:'runtime_start_all',expectedRevision:source.runtimeRevision},403,observer);
  const start=await preview('runtime_start_all');assert.deepEqual(start.targets,['db','api']);assert.equal(start.scope,'runtime');
  assert.ok(!Object.hasOwn(start,'serviceId')&&!Object.hasOwn(start,'definitionRevision'));
  const wrong=execution(start);await request('/api/operator/v2/runtime/execute',{...wrong,confirmationResponse:'wrong'},409);
  assert.ok([...(await services()).values()].every(s=>s.lifecycle.running===false));
  const started=await execute(start);
  assert.deepEqual((await referenceAction('runtime_start_all')).targets,start.targets);await compareAvailability();
  assert.equal((await services()).get('api').lifecycle.running,true);
  const stale=await preview('runtime_stop_all');
  await request('/api/services/api/restart',{confirm:true});
  await ref('/api/services/api/restart',{confirm:true});
  await request('/api/operator/v2/runtime/execute',execution(stale),409);
  const reload=await preview('runtime_reload');assert.deepEqual(reload.targets,['api','db']);await execute(reload);
  assert.deepEqual((await referenceAction('runtime_reload')).targets,reload.targets);await compareAvailability();
  await request('/api/services/api/restart',{confirm:true});
  await ref('/api/services/api/restart',{confirm:true});
  const set=await preview('runtime_set_autostart',{autostart:true});assert.deepEqual(set.targets,[]);await execute(set);
  assert.equal((await availability()).startup.autostart,true);
  await referenceAction('runtime_set_autostart',{autostart:true});await compareAvailability();
  const disable=await preview('runtime_set_autostart',{autostart:false});await execute(disable);assert.equal((await availability()).startup.autostart,false);
  await referenceAction('runtime_set_autostart',{autostart:false});await compareAvailability();
  const recovery=await request('/api/operator/v2/services/api/recovery?limit=1');
  assert.equal(recovery.doctor.id,'service_recovery_doctor');assert.equal(recovery.doctor.expectedRevision,null);assert.equal(recovery.doctor.availability.reasonCode,'not_configured');
  assert.ok(recovery.history.rows.length===1 && recovery.history.rows[0].kind==='restart');
  assert.equal(typeof recovery.history.nextCursor,'string');
  const nativeHistory=(await request('/api/operator/v2/services/api/recovery?limit=25')).history;
  const referenceHistory=(await ref('/api/operator/v2/services/api/recovery?limit=25')).history;
  const normalizeRows=rows=>rows.map(row=>{assert.equal(new Date(row.at).toISOString(),row.at);const result={...row};delete result.at;return result;});
  const referenceDoctorRows=referenceHistory.rows.filter(row=>row.kind==='doctor');
  assert.equal(referenceDoctorRows.length,2);
  assert.ok(referenceDoctorRows.every(row=>row.status==='succeeded' && row.stepCount===0));
  assert.ok(nativeHistory.rows.every(row=>row.kind==='restart'));
  assert.deepEqual(normalizeRows(nativeHistory.rows),normalizeRows(referenceHistory.rows.filter(row=>row.kind==='restart')));
  assert.equal(nativeHistory.truncated,referenceHistory.truncated);
  witnessed.push('actual restart history matches reference; its two additional implicit doctor events remain absent pending #2440');
  const next=await request('/api/operator/v2/services/api/recovery?limit=1&cursor='+encodeURIComponent(recovery.history.nextCursor));
  assert.equal(next.history.sourceRevision,recovery.history.sourceRevision);assert.equal(next.history.rows.length,1);assert.equal(next.history.nextCursor,null);
  await request('/api/operator/v2/services/db/recovery?limit=1&cursor='+encodeURIComponent(recovery.history.nextCursor),undefined,409);
  await request('/api/operator/v2/services/api/recovery?limit=1',undefined,403,observer);
  await request('/api/operator/v2/services/api/recovery?limit=26',undefined,400);
  await request('/api/operator/v2/services/absent/recovery?limit=25',undefined,404);
  if(process.env.FLEET_RUST_CLIENT_PROBE){
    assert.ok(isAbsolute(process.env.FLEET_RUST_CLIENT_PROBE));
    const expected=process.env.FLEET_RUST_CLIENT_SHA256;assert.ok(/^[a-f0-9]{64}$/.test(expected??''),'pinned Rust client digest required');
    assert.equal(createHash('sha256').update(await readFile(process.env.FLEET_RUST_CLIENT_PROBE)).digest('hex'),expected);
    const probe=spawnSync(process.env.FLEET_RUST_CLIENT_PROBE,['fleet'],{env:{...process.env,FLEET_TEST_ORIGIN:origin,FLEET_TEST_ADMIN_TOKEN:admin},timeout:30000,maxBuffer:16384});
    assert.equal(probe.status,0,'actual Rust client probe');
    assert.ok(!String(probe.stdout).includes(admin) && !String(probe.stderr).includes(admin));
    assert.deepEqual(JSON.parse(String(probe.stdout)),{defaultActions:2,extendedActions:4,extended:true,startup:false,recoveryService:'api',doctorAvailable:false,historyRows:2});
    witnessed.push('actual Rust client reads');
  }
  const stop=await preview('runtime_stop_all');assert.deepEqual(stop.targets,['api','db']);await execute(stop);
  assert.deepEqual((await referenceAction('runtime_stop_all')).targets,stop.targets);await compareAvailability();
  witnessed.push('actual reference startup and all four ordered runtime previews/effects; empty reload disagreement retained');
  assert.ok([...(await services()).values()].every(s=>s.lifecycle.running===false));
  const sessionOne=(await request('/api/runtime/auth/local',{method:'token',token:admin},200,null)).session.token;
  const sessionTwo=(await request('/api/runtime/auth/local',{method:'token',token:admin},200,null)).session.token;
  const sessionSource=await request('/api/operator/v2/runtime/availability?actions=extended',undefined,200,sessionOne);
  const sessionPlan=await request('/api/operator/v2/runtime/preview',{actionId:'runtime_set_autostart',autostart:false,expectedRevision:sessionSource.runtimeRevision},200,sessionOne);
  const sessionArgs=execution(sessionPlan);
  await request('/api/operator/v2/runtime/execute',sessionArgs,409,sessionTwo);
  const sessionResult=await request('/api/operator/v2/runtime/execute',sessionArgs,200,sessionOne);
  const sessionPath='/api/operator/v2/operations/'+sessionResult.operation.operationId;
  await request(sessionPath,undefined,404,sessionTwo);
  await request(sessionPath,undefined,404,admin);
  assert.deepEqual((await request(sessionPath,undefined,200,sessionOne)).operation,sessionResult.operation);
  await request('/api/runtime/auth/logout',{},200,sessionOne);
  await request(sessionPath,undefined,401,sessionOne);
  witnessed.push('distinct authenticated sessions cannot execute or read peer grants; revoked session denied');
  assert.equal(await owner.close(),true);owner=null;await open();
  // Revoke the actual initiating session between policy evaluation and reply.
  assert.equal(await owner.close(),true);owner=null;
  const heldPolicy=join(root,'held-fleet-worker');
  await copyFile(join(bin,'examples','faults'),heldPolicy);
  await open(heldPolicy);
  const retiringSession=(await request('/api/runtime/auth/local',{method:'token',token:admin},200,null)).session.token;
  const beforeRevocation=await availability();
  const revokePlan=await request('/api/operator/v2/runtime/preview',{actionId:'runtime_set_autostart',autostart:!beforeRevocation.startup.autostart,expectedRevision:beforeRevocation.runtimeRevision},200,retiringSession);
  const inflight=request('/api/operator/v2/runtime/execute',execution(revokePlan),403,retiringSession).then(()=>true,()=>false);
  const deadline=Date.now()+2000;
  while(!await readFile(join(root,'fleet.waiting')).catch(()=>null)){
    assert.ok(Date.now()<deadline,'worker must receive execution');
    await new Promise(done=>setTimeout(done,5));
  }
  await request('/api/runtime/auth/logout',{},200,retiringSession);
  await writeFile(join(root,'fleet.release'),'',{flag:'wx'});
  assert.equal(await inflight,true,'retired session must be denied after policy');
  assert.equal((await availability()).startup.autostart,beforeRevocation.startup.autostart);
  witnessed.push('logout between Fleet decision and dispatch prevents effects');
  assert.equal(await owner.close(),true);owner=null;await open();
  const replay=await request('/api/operator/v2/runtime/execute',started.args);assert.deepEqual(replay,started.submission);
  assert.ok([...(await services()).values()].every(s=>s.lifecycle.running===false));
  witnessed.push('durable replay after owner reopen does not restart');
  if(process.env.FLEET_RUST_CLIENT_PROBE){
    const client=process.env.FLEET_RUST_CLIENT_PROBE;
    assert.equal(createHash('sha256').update(await readFile(client)).digest('hex'),process.env.FLEET_RUST_CLIENT_SHA256);
    const consumed=spawnSync(client,['fleet-execute'],{env:{PATH:'',...Object.fromEntries(['SystemRoot','WINDIR','TEMP','TMP'].filter(k=>process.env[k]).map(k=>[k,process.env[k]])),FLEET_TEST_ORIGIN:origin,FLEET_TEST_ADMIN_TOKEN:admin,FLEET_TEST_OBSERVER_TOKEN:observer},timeout:60000,maxBuffer:16384});
    assert.equal(consumed.status,0,'actual Rust Client fleet execution');
    for(const secret of [admin,observer,sentinel,root])assert.ok(!String(consumed.stdout).includes(secret)&&!String(consumed.stderr).includes(secret));
    assert.deepEqual(JSON.parse(String(consumed.stdout)),{fleetExecute:true,actions:['runtime_start_all','runtime_reload','runtime_set_autostart','runtime_set_autostart','runtime_stop_all'],observerRefused:true,orderedTargets:true,scalarVerified:true,reloadScalarUnverified:true,emptyReloadUnavailable:true,receiptRead:true});
    assert.ok([...(await services()).values()].every(s=>s.lifecycle.running===false));assert.equal((await availability()).startup.autostart,false);
    witnessed.push('actual Rust Client executes all four actions, reads same-root receipts and independently verifies observable scalars; reload scalar remains unverified');
  }
  assert.equal(await owner.close(),true);owner=null;
  assert.equal(await reference.close(),true);reference=null;
  const manifestPath=join(catalog,'api/service.json');
  const manifest=JSON.parse(await readFile(manifestPath,'utf8'));
  manifest.doctor={enabled:true,steps:[{name:'declared-only',command:join(bin,'lasso-process-fixture'),args:['sleep']}]};
  await writeFile(manifestPath,JSON.stringify(manifest));
  await open();
  reference=fixture(process.execPath,[fileURLToPath(new URL('./fleet-reference.mjs',import.meta.url)),join(root,'reference'),catalog],process.env);
  referenceOrigin=await reference.ready;
  const declaredDoctor=(await request('/api/operator/v2/services/api/recovery?limit=25')).doctor;
  const referenceDoctor=(await ref('/api/operator/v2/services/api/recovery?limit=25')).doctor;
  assert.equal(referenceDoctor.availability.available,true);
  assert.equal(declaredDoctor.availability.available,false);
  assert.equal(declaredDoctor.availability.reasonCode,'source_unavailable');
  assert.equal(declaredDoctor.expectedRevision,null);
  for(const field of ['id','requiredProfile','requiredScopes','confirmationPolicy','bindingRequirements'])assert.deepEqual(declaredDoctor[field],referenceDoctor[field]);
  witnessed.push('configured doctor deliberately unavailable with null grant pending #2416; reference executor available');
  assert.equal(await owner.close(),true);owner=null;
  assert.equal(await reference.close(),true);reference=null;
  manifest.artifact={kind:'archive',source:{type:'github-release',repo:'fixture/fleet',tag:'v1'},platforms:{default:{assetName:'fixture.zip',archiveType:'zip',command:'fixture',sha256:'a'.repeat(64)}}};
  await writeFile(manifestPath,JSON.stringify(manifest));
  await open();
  const unprepared=await availability();
  const refusedStart=unprepared.mutationBindings.find(binding=>binding.actionId==='runtime_start_all');
  assert.equal(refusedStart.availability.available,false);
  assert.equal(refusedStart.availability.reasonCode,'dependency_blocked');
  assert.equal(refusedStart.expectedRevision,null);
  await request('/api/operator/v2/runtime/preview',{actionId:'runtime_start_all',expectedRevision:unprepared.runtimeRevision},422);
  assert.ok([...(await services()).values()].every(s=>s.lifecycle.running===false));
  witnessed.push('uninstalled artifact blocks fleet start without downloads or process effects');
  passed=true;
}finally{
  if(owner)assert.equal(await owner.close(),true,'fleet listener shutdown');
  if(reference)assert.equal(await reference.close(),true,'reference owned-child shutdown');
  if(passed)await rm(root,{recursive:true,force:true});else console.error('Retained generated fleet evidence at '+root);
}
console.log(JSON.stringify({ok:true,scope:nativeOnly?'native-fleet-http':'native-fleet-http-and-client',witnessed,limits:['generated local native processes','doctor execution unavailable pending #2416','reference empty reload is refused under unchanged Go target contract','reference and backend qualification remain separate']}));
