// Black-box proof with packaged Rust binaries and generated disposable inputs.
import {schedules, exerciseDagu, referenceDagu} from './dagu.mjs';
import assert from 'node:assert/strict';
import {actionProof} from './schedule-actions.mjs';
import {spawn,spawnSync} from 'node:child_process';
import {randomBytes} from 'node:crypto';
import {once} from 'node:events';
import {mkdir,mkdtemp,writeFile,rm,readFile} from 'node:fs/promises';
import {createServer,connect} from 'node:net';
import {tmpdir} from 'node:os';
import {join,isAbsolute} from 'node:path';
import {createInterface} from 'node:readline';
import {setTimeout as delay} from 'node:timers/promises';
const bin=process.argv[2];assert.ok(bin && isAbsolute(bin),'absolute binary directory required');
if(process.argv[3]==="--reference"){
  const {actorHasPermission,permissionActorFromRuntimeAuth}=await import("../../dist/runtime/permissions/enforcement.js");
  const owner=permissionActorFromRuntimeAuth({actor:{kind:"local-token",actorId:"owner",authenticated:true}});
  assert.equal(actorHasPermission(owner,"service.action.run"),true);
  for(const [permissions,ok] of [[["service.action.run"],true],[["workspace:read"],false],[[],false]]){
    const scoped=permissionActorFromRuntimeAuth({actor:{kind:"zitadel-user",actorId:"scoped",authenticated:true,permissions}});
    assert.equal(actorHasPermission(scoped,"service.action.run"),ok);
  }
}
const exe=process.platform==='win32'?'.exe':'';
const tool=n=>join(bin,n+exe);
const key=()=>randomBytes(32).toString('hex');
let admin=key();const observer=key(),sentinel=key();
const root=await mkdtemp(join(tmpdir(),'lasso-2251-'));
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
  actions:{external:{mode:'built-in',nativeAction:'start',schedules},start:{mode:'built-in',nativeAction:'start',permissions:['service.action.run'],requiresConfirmation:true},stop:{mode:'built-in',nativeAction:'stop',schedules:{minute:{cron:'* * * * *'}}},
    restart:{mode:'built-in',nativeAction:'restart'},command:{mode:'command',command:sentinel},
    restricted:{mode:'built-in',nativeAction:'start',permissions:['ungranted']},
    manual:{mode:'built-in',nativeAction:'start',manualOnly:true,schedules:{...schedules,minute:{cron:'* * * * *'}}},
    mixed:{mode:'built-in',nativeAction:'start',permissions:['service.action.run','service:configure']},
    badParent:{mode:'workflow',permissions:['*'],steps:[{id:'start',actionId:'start'}]},
    badChild:{mode:'workflow',permissions:['service.action.run'],steps:[{id:'mixed',actionId:'mixed'}]},
    cycle:{mode:'workflow',permissions:['service.action.run'],steps:[{id:'start',actionId:'start'},{id:'stop',actionId:'stop'}],
      schedules:{minute:{cron:'* * * * *',timezone:'UTC',parameters:{}},invalid:{cron:'*/0 * * * *'},disabled:{cron:'* * * * *',enabled:false}}}}};
await writeFile(manifestPath,JSON.stringify(manifest));
let gateway,api,events=[],closed=true;const passed=[];
function diagnostic(){
  const text=gateway?.diagnostic??'';
  return ['state owner or write permissions are untrusted','explicit absolute paths required',
    'legacy state requires migration','another workflow owner holds the ledger',
    'private synthetic credential required','unexpected worker identity'].find(code=>text.includes(code))??'unclassified_native_failure';
}
async function launch(){
  events=[];gateway=spawn(tool('lasso-gateway'),[workspace,catalog,tool('lasso-process-custodian'),tool('lasso-api')],
    {env:{...nativeEnv,SERVICE_LASSO_API_TOKEN:admin,LASSO_OBSERVER_TOKEN:observer},stdio:['pipe','pipe','pipe']});
  gateway.done=once(gateway,'exit');gateway.diagnostic='';gateway.stderr.on('data',b=>{gateway.diagnostic=(gateway.diagnostic+b.toString()).slice(0,8192);});closed=false;
  const lines=createInterface({input:gateway.stdout});lines.on('line',line=>{try{events.push(JSON.parse(line));}catch{}});
  await until(()=>{if(gateway.exitCode!==null)throw Error('gateway startup failed: '+diagnostic());return events.find(e=>e.event==='ready');},15000);api=events.find(e=>e.event==='ready').api;
}
async function close(){
  if(closed)return;gateway.stdin.end();const [code]=await Promise.race([gateway.done,delay(12000,undefined,{ref:false}).then(()=>{throw Error('gateway shutdown timeout');})]);
  assert.equal(code,0,'gateway shutdown failed: '+diagnostic());closed=true;
}
async function until(fn,ms=10000){const end=Date.now()+ms;while(Date.now()<end){const v=await fn();if(v)return v;await delay(50);}throw Error('condition timeout');}
async function request(path,{body,token=admin,status=200,idempotency}={}){
  const headers={authorization:`Bearer ${token}`};if(body!==undefined)headers['content-type']='application/json';if(idempotency)headers['idempotency-key']=idempotency;
  const response=await fetch(api+path,{method:body===undefined?'GET':'POST',headers,body:body===undefined?undefined:JSON.stringify(body),signal:AbortSignal.timeout(8000)});
  const raw=await response.text();for(const hidden of [root,admin,observer,sentinel])for(const representation of [hidden,JSON.stringify(hidden).slice(1,-1)])assert.ok(!raw.includes(representation),'private data projected');
  assert.equal(response.status,status,`${path}: ${raw}`);return JSON.parse(raw);
}
const route=a=>`/api/services/demo/actions/${a}/runs`;
const submit=(a,idempotency,extra={})=>request(route(a),{body:{confirm:true,...extra},idempotency});
async function runs(a='cycle'){return (await request(route(a))).runs;}
async function terminal(a,id){return until(async()=>{const r=(await runs(a)).find(r=>r.runId===id);return r && !['pending','running'].includes(r.status)?r:null;});}
async function status(){return (await request('/api/services')).services.find(s=>s.id==='demo').lifecycle;}
async function health(){return new Promise((resolve,reject)=>{const socket=connect(port,'127.0.0.1');socket.setTimeout(3000);socket.once('data',b=>{socket.destroy();resolve(b.toString());});socket.once('error',reject);socket.once('timeout',()=>{socket.destroy();reject(Error('health timeout'));});});}
try{
  await launch();
  for(const path of [route('cycle'),'/api/services/demo/actions']){
    await request(path,{token:'invalid',status:401});await request(path,{token:observer,status:403});
  }
  await request(route('start'),{body:{confirm:true},token:observer,status:403,idempotency:key()});
  await request(route('start'),{body:{},status:409,idempotency:key()});
  await request(route('start'),{body:{confirm:true},status:409});
  for(const [action,extra] of [['command',{}],['restricted',{}],['mixed',{}],['badParent',{}],['badChild',{}],['start',{actor:'admin'}],['start',{payloadRef:'private'}],['start',{payload:{password:sentinel}}],['start',{workflowId:root}]])
    await request(route(action),{body:{confirm:true,...extra},status:409,idempotency:key()});
  assert.equal((await status()).running,false);passed.push('authentication-confirmation-capability-denials');
  await exerciseDagu({request,route,key,observer,submit,terminal,health,runs,status,close,launch});
  passed.push('dagu-one-shot-replay');
  if (!process.argv.includes('--native-only')) {
    await referenceDagu();
    passed.push('dagu-reference-admission');
  }
  const manualKey=key();const first=await submit('start',manualKey);assert.equal((await terminal('start',first.run.runId)).status,'succeeded');
  assert.equal(await health(),'owned-health\n');const pid=(await status()).pid;assert.ok(pid>0);
  const replay=await submit('start',manualKey);assert.equal(replay.run.runId,first.run.runId);assert.equal((await status()).pid,pid);
  await request(route('stop'),{body:{confirm:true},idempotency:manualKey,status:409});passed.push('real-operator-effect-replay');
  // Kill only the policy child whose identity the owned gateway reported.
  process.kill(events.find(e=>e.event==='ready').pid,'SIGKILL');
  await until(()=>events.some(e=>e.event==='recovered'));
  assert.equal((await status()).pid,pid);assert.equal(await health(),'owned-health\n');passed.push('policy-api-restart-preserves-service-identity');
  const stop=await submit('stop',key());assert.equal((await terminal('stop',stop.run.runId)).status,'succeeded');
  for(const [a,extra] of [['cycle',{source:'scheduler'}],['cycle',{source:'scheduler',workflowId:'wrong',scheduleId:'minute'}],
    ['cycle',{source:'scheduler',workflowId:'demo.cycle.invalid',scheduleId:'invalid'}],['cycle',{source:'scheduler',workflowId:'demo.cycle.disabled',scheduleId:'disabled'}],
    ['manual',{source:'scheduler',workflowId:'demo.manual.minute',scheduleId:'minute'}]])
    await request(route(a),{body:{confirm:true,...extra},idempotency:key(),status:409});
  if(Date.now()%60000>55000)await delay(60100-Date.now()%60000);
  const schedule={source:'scheduler',workflowId:'demo.cycle.minute',scheduleId:'minute',params:{}};
  const scheduled=await submit('cycle',key(),schedule);const original=scheduled.run.runId;
  const duplicate=await submit('cycle',key(),schedule);assert.equal(duplicate.run.runId,original);
  assert.equal((await terminal('cycle',original)).status,'succeeded');
  const pending=await until(async()=> (await runs()).find(r=>r.status==='pending'));
  assert.equal(pending.dueAtMs-scheduled.run.dueAtMs,60000);passed.push('declared-schedule-effect-deduplication');
  await close();await launch();
  const reopened=await runs();assert.equal(reopened.find(r=>r.runId===original).status,'succeeded');
  assert.ok(reopened.some(r=>r.runId===pending.runId && r.dueAtMs===pending.dueAtMs));
  assert.equal((await submit('cycle',key(),schedule)).run.runId,original);passed.push('gateway-restart-persists-family-and-occurrence');
  // Wait for the next real UTC occurrence, then verify its two supervised tasks.
  const recurring=await until(async()=>{const r=(await runs()).find(r=>r.runId===pending.runId);return r?.status==='succeeded'?r:null;},70000);
  assert.deepEqual(recurring.tasks.map(t=>t.status),['succeeded','succeeded']);
  const next=(await runs()).find(r=>r.status==='pending');assert.ok(next);passed.push('real-utc-recurrence-after-restart');
  const cancel=`/api/workflows/runs/${next.runId}/cancel`;
  await request(cancel,{body:{confirm:true},token:observer,status:403});await request(cancel,{body:{},status:409});
  await request(cancel,{body:{confirm:true}});await close();await launch();
  assert.equal((await runs()).find(r=>r.runId===next.runId).status,'cancelled');assert.ok(!(await runs()).some(r=>r.status==='pending'));
  passed.push('durable-cancellation-denials');
  // Persist a future occurrence, then revoke its catalog definition. No live data.
  const stopSchedule={source:'scheduler',workflowId:'demo.stop.minute',scheduleId:'minute'};
  const admitted=await submit('stop',key(),stopSchedule);await terminal('stop',admitted.run.runId);
  const revoked=await until(async()=> (await runs('stop')).find(r=>r.status==='pending'));
  const revokedManifest=structuredClone(manifest);revokedManifest.actions.stop.nativeAction='start';
  await writeFile(manifestPath,JSON.stringify(revokedManifest));
  const failed=await until(async()=>{const r=(await runs('stop')).find(r=>r.runId===revoked.runId);return r?.status==='failed'?r:null;},70000);
  assert.equal(failed.error,'workflow_authority_changed');assert.equal((await status()).running,false);passed.push('dispatch-definition-revocation');
  await close();
  // Inspect only our disposable private records after owned runtime teardown.
  const ledger=JSON.parse(await readFile(join(workspace,'.service-lasso','native-state','workflows','ledger.json'),'utf8'));
  assert.ok(ledger.runs.every(r=>r.service.ownerBinding && !JSON.stringify(r).includes(admin)));
  passed.push('private-ledger-and-owned-teardown');
  const full = process.argv[4] === "--linked-actions";
  if (full) passed.push(...actionProof(bin, process.argv[3], process.argv[5]));
  console.log(JSON.stringify({suite:'scheduled-api',ok:true,passed,unsupported:full?[]:['command','handler','payloadRef','unknown-permissions'],platform:process.platform}));
}finally{
  await close();await rm(root,{recursive:true,force:true});
}
