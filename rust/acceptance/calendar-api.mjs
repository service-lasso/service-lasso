// Black-box proof with packaged Rust binaries and generated disposable inputs.
import assert from 'node:assert/strict';
import {actionProof} from './schedule-actions.mjs';
import {spawnSync} from 'node:child_process';
import {randomBytes} from 'node:crypto';
import {once} from 'node:events';
import {mkdir,mkdtemp,writeFile,rm,readFile} from 'node:fs/promises';
import {createServer,connect} from 'node:net';
import {tmpdir} from 'node:os';
import {join,isAbsolute} from 'node:path';
import {fixture} from './http-fixtures.mjs';
import {setTimeout as delay} from 'node:timers/promises';
const bin=process.argv[2];assert.ok(bin && isAbsolute(bin),'absolute binary directory required');
const exe=process.platform==='win32'?'.exe':'';
const tool=n=>join(bin,n+exe);
const key=()=>randomBytes(32).toString('hex');
let admin=key();const identities=[admin],observer=key(),sentinel=key();
const root=await mkdtemp(join(tmpdir(),'lasso-2279-calendar-'));let complete=false,result;
let gateway,api,events=[],closed=true,closureClean=true;
async function close(){
  if(closed)return closureClean;
  closureClean=await gateway.close();closed=true;return closureClean;
}
try {
const localParts=time=>Object.fromEntries(new Intl.DateTimeFormat('en-US',{timeZone:'Asia/Kathmandu',hourCycle:'h23',hour:'numeric',minute:'numeric'}).formatToParts(time).filter(v=>['hour','minute'].includes(v.type)).map(v=>[v.type,Number(v.value)]));
const a=localParts(Date.now()),b=localParts(Date.now()+60000);
const localCron=`${a.minute},${b.minute} ${a.hour},${b.hour} * * *`;
const workspace=join(root,'workspace'),catalog=join(root,'services'),manifestPath=join(catalog,'demo','service.json');
const nativeEnv={...(process.env.SystemRoot?{SystemRoot:process.env.SystemRoot}:{}),PATH:''};
// Windows mode bits do not establish the private ACL required by state custody.
// Use the existing native, exclusive creation primitive on every host.
const prepared=spawnSync(tool('state-fixture'),[workspace,'create'],{env:nativeEnv,encoding:'utf8',timeout:10000});
assert.equal(prepared.status,0,'native private workspace creation failed');
await mkdir(join(catalog,'demo'),{recursive:true});
const reservation=createServer();reservation.listen(0,'127.0.0.1');await once(reservation,'listening');
const port=reservation.address().port;await new Promise(resolve=>reservation.close(resolve));
const manifest={id:'demo',name:'Demo',executable:tool('lasso-process-fixture'),args:['health',`127.0.0.1:${port}`],ports:{health:port},
  actions:{start:{mode:'built-in',nativeAction:'start',requiresConfirmation:true},stop:{mode:'built-in',nativeAction:'stop',schedules:{minute:{cron:'* * * * *'}}},
    seconds:{mode:'built-in',nativeAction:'start',schedules:{fast:{cron:'*/5 * * * * *',timezone:'Asia/Kathmandu'},year:{cron:'0 * * * * * 2027'},macro:{cron:'@daily'}}},
    restart:{mode:'built-in',nativeAction:'restart'},command:{mode:'command',command:sentinel},
    failing:{mode:'built-in',nativeAction:'stop',requiredState:'running',retrySafe:true,schedules:{disabled:{cron:'* * * * *',failurePolicy:'disable-schedule'},retry:{cron:'* * * * *',failurePolicy:'retry'}}},
    restricted:{mode:'built-in',nativeAction:'start',permissions:['ungranted']},
    manual:{mode:'built-in',nativeAction:'start',manualOnly:true,schedules:{minute:{cron:'* * * * *'}}},
    identity:{mode:'built-in',nativeAction:'start',schedules:{minute:{cron:'* * * * *'}}},
    cycle:{mode:'workflow',steps:[{id:'start',actionId:'start'},{id:'stop',actionId:'stop'}],
      schedules:{minute:{cron:'* * * * *',timezone:'Asia/Kathmandu',parameters:{}},local:{cron:localCron,timezone:'Asia/Kathmandu'},invalid:{cron:'*/0 * * * *'},disabled:{cron:'* * * * *',enabled:false}}}}};
await writeFile(manifestPath,JSON.stringify(manifest));
const passed=[];
async function launch(){
  assert.ok(closed&&closureClean,'prior owned gateway must close before reopening');
  events=[];gateway=fixture(tool('lasso-gateway'),[workspace,catalog,tool('lasso-process-custodian'),tool('lasso-api')],
    {...nativeEnv,SERVICE_LASSO_API_TOKEN:admin,LASSO_OBSERVER_TOKEN:observer},
    {startupMs:15000,shutdownMs:12000,killMs:3000,onEvent:event=>{
      assert.ok(event&&typeof event==='object'&&!Array.isArray(event),'native event object required');events.push(event);
    }});
  closed=false;closureClean=true;api=await gateway.ready;
  assert.ok(events.some(event=>event.event==='ready'&&new URL(event.api).origin===api),'owned gateway ready record required');
}
async function until(fn,ms=10000){const end=Date.now()+ms;while(Date.now()<end){const v=await fn();if(v)return v;await delay(50);}throw Error('condition timeout');}
async function request(path,{body,token=admin,status=200,idempotency}={}){
  const headers={authorization:`Bearer ${token}`};if(body!==undefined)headers['content-type']='application/json';if(idempotency)headers['idempotency-key']=idempotency;
  const response=await fetch(api+path,{method:body===undefined?'GET':'POST',headers,body:body===undefined?undefined:JSON.stringify(body),signal:AbortSignal.timeout(8000)});
  const raw=await response.text();for(const hidden of [root,...identities,observer,sentinel])for(const representation of [hidden,JSON.stringify(hidden).slice(1,-1)])assert.ok(!raw.includes(representation),'private data projected');
  assert.equal(response.status,status,`${path}: ${raw}`);return JSON.parse(raw);
}
const route=a=>`/api/services/demo/actions/${a}/runs`;
const submit=(a,idempotency,extra={})=>request(route(a),{body:{confirm:true,...extra},idempotency});
async function runs(a='cycle'){return (await request(route(a))).runs;}
async function terminal(a,id){return until(async()=>{const r=(await runs(a)).find(r=>r.runId===id);return r && !['pending','running'].includes(r.status)?r:null;});}
async function status(){return (await request('/api/services')).services.find(s=>s.id==='demo').lifecycle;}
async function health(){return new Promise((resolve,reject)=>{const socket=connect(port,'127.0.0.1');socket.setTimeout(3000);socket.once('data',b=>{socket.destroy();resolve(b.toString());});socket.once('error',reject);socket.once('timeout',()=>{socket.destroy();reject(Error('health timeout'));});});}
  await launch();
  for(const path of [route('cycle'),'/api/services/demo/actions']){
    await request(path,{token:'invalid',status:401});await request(path,{token:observer,status:403});
  }
  await request(route('start'),{body:{confirm:true},token:observer,status:403,idempotency:key()});
  await request(route('start'),{body:{},status:409,idempotency:key()});
  await request(route('start'),{body:{confirm:true},status:409});
  for(const [action,extra] of [['command',{}],['restricted',{}],['start',{actor:'admin'}],['start',{payloadRef:'private'}],['start',{payload:{password:sentinel}}],['start',{workflowId:root}]])
    await request(route(action),{body:{confirm:true,...extra},status:409,idempotency:key()});
  assert.equal((await status()).running,false);passed.push('authentication-confirmation-capability-denials');
  const manualKey=key();const first=await submit('start',manualKey);assert.equal((await terminal('start',first.run.runId)).status,'succeeded');
  assert.equal(await health(),'owned-health\n');const pid=(await status()).pid;assert.ok(pid>0);
  const replay=await submit('start',manualKey);assert.equal(replay.run.runId,first.run.runId);assert.equal((await status()).pid,pid);
  await request(route('stop'),{body:{confirm:true},idempotency:manualKey,status:409});passed.push('real-operator-effect-replay');
  // Kill only the policy child whose identity the owned gateway reported.
  const ownedWorker=events.findLast(e=>['ready','recovered'].includes(e.event));
  assert.ok(Number.isInteger(ownedWorker.pid)&&ownedWorker.pid>0&&Number.isInteger(ownedWorker.epoch));process.kill(ownedWorker.pid,'SIGKILL');
  await until(()=>events.some(e=>e.event==='recovered'&&e.epoch>ownedWorker.epoch&&e.pid!==ownedWorker.pid));
  assert.equal((await status()).pid,pid);assert.equal(await health(),'owned-health\n');passed.push('policy-api-restart-preserves-service-identity');
  const stop=await submit('stop',key());assert.equal((await terminal('stop',stop.run.runId)).status,'succeeded');
  for(const [a,extra] of [['cycle',{source:'scheduler'}],['cycle',{source:'scheduler',workflowId:'wrong',scheduleId:'minute'}],
    ['cycle',{source:'scheduler',workflowId:'demo.cycle.invalid',scheduleId:'invalid'}],['cycle',{source:'scheduler',workflowId:'demo.cycle.disabled',scheduleId:'disabled'}],
    ['manual',{source:'scheduler',workflowId:'demo.manual.minute',scheduleId:'minute'}]])
    await request(route(a),{body:{confirm:true,...extra},idempotency:key(),status:409});
  const local=await submit('cycle',key(),{source:'scheduler',workflowId:'demo.cycle.local',scheduleId:'local'});
  assert.equal((await terminal('cycle',local.run.runId)).status,'succeeded');
  assert.ok(Math.abs(Date.now()-local.run.dueAtMs)<60000,'non-UTC local-hour slot maps to current UTC minute');
  const localNext=await until(async()=> (await runs()).find(r=>r.status==='pending'));
  await request(`/api/workflows/runs/${localNext.runId}/cancel`,{body:{confirm:true}});
  passed.push('real-quarter-hour-offset-calendar-slot');
  if(Date.now()%60000>55000)await delay(60100-Date.now()%60000);
  const schedule={source:'scheduler',workflowId:'demo.cycle.minute',scheduleId:'minute',params:{}};
  const scheduled=await submit('cycle',key(),schedule);const original=scheduled.run.runId;
  const duplicate=await submit('cycle',key(),schedule);assert.equal(duplicate.run.runId,original);
  assert.equal((await terminal('cycle',original)).status,'succeeded');
  const pending=await until(async()=> (await runs()).find(r=>r.status==='pending'));
  assert.equal(pending.dueAtMs-scheduled.run.dueAtMs,60000);passed.push('declared-schedule-effect-deduplication');
  assert.equal(await close(),true,'owned gateway shutdown must be confirmed');await launch();
  const reopened=await runs();assert.equal(reopened.find(r=>r.runId===original).status,'succeeded');
  assert.ok(reopened.some(r=>r.runId===pending.runId && r.dueAtMs===pending.dueAtMs));
  assert.equal((await submit('cycle',key(),schedule)).run.runId,original);passed.push('gateway-restart-persists-family-and-occurrence');
  // Wait for the next real UTC occurrence, then verify its two supervised tasks.
  const recurring=await until(async()=>{const r=(await runs()).find(r=>r.runId===pending.runId);return r?.status==='succeeded'?r:null;},70000);
  assert.deepEqual(recurring.tasks.map(t=>t.status),['succeeded','succeeded']);
  const next=(await runs()).find(r=>r.status==='pending');assert.ok(next);passed.push('real-iana-calendar-recurrence-after-restart');
  const cancel=`/api/workflows/runs/${next.runId}/cancel`;
  await request(cancel,{body:{confirm:true},token:observer,status:403});await request(cancel,{body:{},status:409});
  await request(cancel,{body:{confirm:true}});assert.equal(await close(),true,'owned gateway shutdown must be confirmed');await launch();
  assert.equal((await runs()).find(r=>r.runId===next.runId).status,'cancelled');assert.ok(!(await runs()).some(r=>r.status==='pending'));
  passed.push('durable-cancellation-denials');
  const privateLedger=async()=>JSON.parse(await readFile(join(workspace,'.service-lasso/native-state/workflows/ledger.json'),'utf8'));
  const disabled=await submit('failing',key(),{source:'scheduler',workflowId:'demo.failing.disabled',scheduleId:'disabled'});
  assert.equal((await terminal('failing',disabled.run.runId)).status,'failed');
  let ledger=await privateLedger();assert.equal(ledger.version,2);assert.ok(ledger.disabled_families.length===1);
  assert.equal(await close(),true,'owned gateway shutdown must be confirmed');await launch();assert.ok(!(await runs('failing')).some(r=>r.status==='pending'));
  passed.push('real-definite-failure-disable-family-reopen');
  const retry=await submit('failing',key(),{source:'scheduler',workflowId:'demo.failing.retry',scheduleId:'retry'});
  const pendingRetry=await until(async()=>{const r=(await privateLedger()).runs.find(r=>r.id===retry.run.runId);return r?.tasks[0].retry_at_ms?r:null;});
  assert.equal(pendingRetry.tasks[0].attempts,1);const retryAt=pendingRetry.tasks[0].retry_at_ms;
  assert.equal(await close(),true,'owned gateway shutdown must be confirmed');await launch();const recovered=(await privateLedger()).runs.find(r=>r.id===retry.run.runId);assert.equal(recovered.tasks[0].retry_at_ms,retryAt);
  const restart=await submit('start',key());assert.equal((await terminal('start',restart.run.runId)).status,'succeeded');assert.equal(await health(),'owned-health\n');
  const retried=await until(async()=>{const r=(await runs('failing')).find(r=>r.runId===retry.run.runId);return r?.status==='succeeded'?r:null;},75000);
  ledger=await privateLedger();assert.equal(ledger.runs.find(r=>r.id===retry.run.runId).tasks[0].attempts,2);
  assert.ok(Date.now()>=retryAt);assert.equal((await status()).running,false);
  assert.ok(ledger.runs.some(r=>r.action_id==='failing'&&r.status==='skipped'),'overlap while retry pending skips next due slot');
  const retryNext=(await runs('failing')).find(r=>r.status==='pending');assert.ok(retryNext);await request(`/api/workflows/runs/${retryNext.runId}/cancel`,{body:{confirm:true}});
  passed.push('definite-opted-retry-deadline-survives-reopen-and-overlap-skips');
  // Persist a future occurrence, then revoke its catalog definition. No live data.
  const stopSchedule={source:'scheduler',workflowId:'demo.stop.minute',scheduleId:'minute'};
  const admitted=await submit('stop',key(),stopSchedule);await terminal('stop',admitted.run.runId);
  const revoked=await until(async()=> (await runs('stop')).find(r=>r.status==='pending'));
  const revokedManifest=structuredClone(manifest);revokedManifest.actions.stop.nativeAction='start';
  await writeFile(manifestPath,JSON.stringify(revokedManifest));
  const failed=await until(async()=>{const r=(await runs('stop')).find(r=>r.runId===revoked.runId);return r?.status==='failed'?r:null;},70000);
  assert.equal(failed.error,'workflow_authority_changed');assert.equal((await status()).running,false);passed.push('dispatch-definition-revocation');
  // Revoke the credential while one declared start occurrence is queued.
  // Restore the original fixture definition first so owner refusal is isolated
  // from the declaration-revocation case above.
  for(const row of (await runs('stop')).filter(r=>r.status==='pending'))await request(`/api/workflows/runs/${row.runId}/cancel`,{body:{confirm:true}});
  await writeFile(manifestPath,JSON.stringify(manifest));
  assert.equal(await close(),true,'owned gateway shutdown must be confirmed');await launch();
  if(Date.now()%60000>1000)await delay(60100-Date.now()%60000);
  const ownerSchedule={source:'scheduler',workflowId:'demo.identity.minute',scheduleId:'minute'};
  const owned=await submit('identity',key(),ownerSchedule);assert.equal((await terminal('identity',owned.run.runId)).status,'succeeded');assert.equal(await health(),'owned-health\n');
  const queuedOwner=await until(async()=>(await runs('identity')).find(r=>r.status==='pending'));
  const stoppedOwner=await submit('stop',key());assert.equal((await terminal('stop',stoppedOwner.run.runId)).status,'succeeded');
  assert.equal(await close(),true,'owned gateway shutdown must be confirmed');
  const previousAdmin=admin;admin=key();identities.push(admin);await launch();
  await request('/api/services',{token:previousAdmin,status:401});assert.deepEqual(await runs('identity'),[]);
  await request(`/api/workflows/runs/${queuedOwner.runId}/cancel`,{body:{confirm:true},status:404});
  const refusedOwner=await until(async()=>{const r=(await privateLedger()).runs.find(r=>r.id===queuedOwner.runId);return r?.status==='failed'?r:null;},70000);
  assert.equal(refusedOwner.error,'workflow_authority_changed');assert.ok(!refusedOwner.tasks.some(t=>t.status==='succeeded'));
  assert.equal((await status()).running,false);assert.deepEqual(await runs('identity'),[]);
  const newOwner=await submit('start',key());assert.equal((await terminal('start',newOwner.run.runId)).status,'succeeded');assert.equal(await health(),'owned-health\n');
  const newStop=await submit('stop',key());assert.equal((await terminal('stop',newStop.run.runId)).status,'succeeded');
  passed.push('credential-rotation-denies-old-calendar-and-admits-new-owner');
  const secondsRequest=scheduleId=>({source:'scheduler',scheduleId,workflowId:'demo.seconds.'+scheduleId});
  for(const id of ['year','macro'])await request(route('seconds'),{body:{confirm:true,...secondsRequest(id)},idempotency:key(),status:409});
  const beforeFast=Date.now();
  const fast=await submit('seconds',key(),secondsRequest('fast'));
  assert.ok(fast.run.dueAtMs>=Math.floor(beforeFast/1000)*1000 && fast.run.dueAtMs<=Date.now()+5000);
  assert.equal(fast.run.dueAtMs%5000,0);
  assert.equal((await terminal('seconds',fast.run.runId)).status,'succeeded');
  assert.equal(await health(),'owned-health\n');
  const successor=await until(async()=>(await runs('seconds')).find(r=>r.dueAtMs===fast.run.dueAtMs+5000));
  assert.equal((await submit('seconds',key(),secondsRequest('fast'))).run.runId,fast.run.runId);
  assert.equal(await close(),true);
  if(process.argv[3]){
    const previous=name=>join(process.argv[3],name+exe);
    const ledgerPath=join(workspace,'.service-lasso/native-state/workflows/ledger.json');
    const before=await readFile(ledgerPath);
    const old=spawnSync(previous('lasso-gateway'),[workspace,catalog,previous('lasso-process-custodian'),previous('lasso-api')],{env:{...nativeEnv,SERVICE_LASSO_API_TOKEN:admin,LASSO_OBSERVER_TOKEN:observer},timeout:10000,encoding:'utf8'});
    assert.ifError(old.error);
    assert.notEqual(old.status,0);
    // Historical b7f4070d announces readiness too early (#2425). Never
    // use that signal as a rollback grant or interpret refusal as recovery.
    if(process.argv[4]==="--linked-actions")assert.ok(!old.stdout.includes('"event":"ready"'));
    else if(old.stdout.includes('"event":"ready"'))console.error('Historical reader announced early readiness before refusing ledger; rollback blocked (#2425)');
    assert.match(old.stderr,/unsupported_schedule/);
    assert.deepEqual(await readFile(ledgerPath),before);
  }
  await launch();
  assert.equal((await terminal('seconds',successor.runId)).status,'succeeded');
  assert.equal(await health(),'owned-health\n');
  const queued=await until(async()=>(await runs('seconds')).find(r=>r.status==='pending'));
  await request('/api/workflows/runs/'+queued.runId+'/cancel',{body:{confirm:true}});
  const drained=await submit('stop',key());
  assert.equal((await terminal('stop',drained.run.runId)).status,'succeeded');
  passed.push('six-field-second-recurrence-and-restart');
  assert.equal(await close(),true,'owned gateway shutdown must be confirmed');
  // Inspect only our disposable private records after owned runtime teardown.
  const finalLedger=JSON.parse(await readFile(join(workspace,'.service-lasso','native-state','workflows','ledger.json'),'utf8'));
  assert.ok(finalLedger.runs.every(r=>r.service.ownerBinding && !identities.some(identity=>JSON.stringify(r).includes(identity))));
  passed.push('private-ledger-and-owned-teardown');
  const full = process.argv[4] === "--linked-actions";
  if (full) passed.push(...actionProof(bin, process.argv[3], process.argv[5]));
  complete=true;result={suite:'calendar-api',ok:true,qualified:full,fixtureDisposition:'removed',passed,unsupported:full?[]:['command','handler','payloadRef','dagu','unknown-permissions'],platform:process.platform};
} finally {
  console.error('Retained generated calendar fixture pending confirmed cleanup: '+root);
  assert.equal(await close(),true,'owned calendar fixture shutdown must be confirmed');
  if(complete){await rm(root,{recursive:true,force:true});console.error('Generated calendar fixture removed after confirmed shutdown: '+root);}
}
console.log(JSON.stringify(result));
