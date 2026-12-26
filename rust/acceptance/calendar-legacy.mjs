// Black-box proof with packaged Rust binaries and generated disposable inputs.
import assert from 'node:assert/strict';
import {spawnSync} from 'node:child_process';
import {randomBytes} from 'node:crypto';
import {once} from 'node:events';
import {mkdir,mkdtemp,writeFile,rm,readFile,stat} from 'node:fs/promises';
import {createServer,connect} from 'node:net';
import {tmpdir} from 'node:os';
import {join,isAbsolute} from 'node:path';
import {fixture} from './http-fixtures.mjs';
import {setTimeout as delay} from 'node:timers/promises';
const bin=process.argv[2],nextBin=process.argv[3];assert.ok(isAbsolute(bin)&&isAbsolute(nextBin));let activeBin=bin;
const exe=process.platform==='win32'?'.exe':'';
const tool=n=>join(activeBin,n+exe);
const key=()=>randomBytes(32).toString('hex');
let admin=key();const observer=key(),sentinel=key();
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
    restart:{mode:'built-in',nativeAction:'restart'},command:{mode:'command',command:sentinel},
    failing:{mode:'built-in',nativeAction:'stop',requiredState:'running',retrySafe:true,schedules:{disabled:{cron:'* * * * *',failurePolicy:'disable-schedule'},retry:{cron:'* * * * *',failurePolicy:'retry'}}},
    restricted:{mode:'built-in',nativeAction:'start',permissions:['ungranted']},
    manual:{mode:'built-in',nativeAction:'start',manualOnly:true,schedules:{minute:{cron:'* * * * *'}}},
    cycle:{mode:'workflow',steps:[{id:'start',actionId:'start'},{id:'stop',actionId:'stop'}],
      schedules:{minute:{cron:'* * * * *',timezone:'Asia/Kathmandu',parameters:{}},local:{cron:localCron,timezone:'Asia/Kathmandu'},invalid:{cron:'*/0 * * * *'},disabled:{cron:'* * * * *',enabled:false}}}}};
manifest.actions={start:{mode:'built-in',nativeAction:'start',requiresConfirmation:true},stop:{mode:'built-in',nativeAction:'stop'},cycle:{mode:'workflow',steps:[{id:'start',actionId:'start'},{id:'stop',actionId:'stop'}],schedules:{minute:{cron:'* * * * *',timezone:'UTC',parameters:{},concurrencyPolicy:'skip-if-running',failurePolicy:'record'}}}};await writeFile(manifestPath,JSON.stringify(manifest));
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
  const raw=await response.text();for(const hidden of [root,admin,observer,sentinel])for(const representation of [hidden,JSON.stringify(hidden).slice(1,-1)])assert.ok(!raw.includes(representation),'private data projected');
  assert.equal(response.status,status,`${path}: ${raw}`);return JSON.parse(raw);
}
const route=a=>`/api/services/demo/actions/${a}/runs`;
const submit=(a,idempotency,extra={})=>request(route(a),{body:{confirm:true,...extra},idempotency});
async function runs(a='cycle'){return (await request(route(a))).runs;}
async function terminal(a,id){return until(async()=>{const r=(await runs(a)).find(r=>r.runId===id);return r && !['pending','running'].includes(r.status)?r:null;});}
async function status(){return (await request('/api/services')).services.find(s=>s.id==='demo').lifecycle;}
async function health(){return new Promise((resolve,reject)=>{const socket=connect(port,'127.0.0.1');socket.setTimeout(3000);socket.once('data',b=>{socket.destroy();resolve(b.toString());});socket.once('error',reject);socket.once('timeout',()=>{socket.destroy();reject(Error('health timeout'));});});}
 await launch();const declaration={source:'scheduler',workflowId:'demo.cycle.minute',scheduleId:'minute',params:{}};
 const admitted=await submit('cycle',key(),declaration);const original=admitted.run.runId;assert.equal((await terminal('cycle',original)).status,'succeeded');const pending=await until(async()=>(await runs()).find(r=>r.status==='pending'));await request(`/api/workflows/runs/${pending.runId}/cancel`,{body:{confirm:true}});assert.equal(await close(),true,'owned gateway shutdown must be confirmed');
 const ledgerPath=join(workspace,'.service-lasso/native-state/workflows/ledger.json');const beforeBytes=await readFile(ledgerPath);const beforeStat=await stat(ledgerPath,{bigint:true});const before=JSON.parse(beforeBytes.toString('utf8'));assert.equal(before.version,1);
 activeBin=nextBin;await launch();assert.equal((await submit('cycle',key(),declaration)).run.runId,original);const rows=await runs();assert.equal(rows.find(r=>r.runId===original).status,'succeeded');assert.equal(rows.find(r=>r.runId===pending.runId).status,'cancelled');assert.equal(await close(),true,'owned gateway shutdown must be confirmed');const afterBytes=await readFile(ledgerPath);const afterStat=await stat(ledgerPath,{bigint:true});const after=JSON.parse(afterBytes.toString('utf8'));assert.equal(after.version,1);assert.deepEqual(after,before,'v1 family identity and ledger preserved');assert.deepEqual(afterBytes,beforeBytes,'v1 ledger bytes unchanged');assert.equal(afterStat.mtimeNs,beforeStat.mtimeNs,'v1 ledger was not rewritten');assert.equal(afterStat.ino,beforeStat.ino,'v1 ledger file identity retained');complete=true;result={suite:'legacy-calendar-family',ok:true,qualified:false,fixtureDisposition:'removed',baselineGatewayCreatedV1:true,newGatewayReplayedSameFamily:true,noUpgrade:true,bytesAndFileIdentityUnchanged:true};
} finally {
  console.error('Retained generated calendar fixture pending confirmed cleanup: '+root);
  assert.equal(await close(),true,'owned calendar fixture shutdown must be confirmed');
  if(complete){await rm(root,{recursive:true,force:true});console.error('Generated calendar fixture removed after confirmed shutdown: '+root);}
}
console.log(JSON.stringify(result));
