// Real Linux gateway, private disposable Broker, no host credentials.
import assert from 'node:assert/strict';
import {spawn} from 'node:child_process';
import {randomBytes} from 'node:crypto';
import {once} from 'node:events';
import {mkdir,mkdtemp,writeFile,rm} from 'node:fs/promises';
import {createServer} from 'node:http';
import {tmpdir} from 'node:os';
import {join,resolve} from 'node:path';
import {createInterface} from 'node:readline';
import {buildManagedWorkflowRegistry} from '../../../dist/runtime/workflows/registry.js';

const key=()=>randomBytes(32).toString('hex');
const mcp=key(), admin=key(), observer=key(), privateToken=key(), sentinel=key();
const root=await mkdtemp(join(tmpdir(),'management-')), bin=resolve(process.argv[2]);
const workspace=join(root,'work'), catalog=join(root,'services'), serviceRoot=join(catalog,'demo');
await mkdir(workspace,{mode:0o700});
await mkdir(serviceRoot,{recursive:true});
const manifest={id:'demo',name:'Demo',executable:join(bin,'lasso-process-fixture'),args:['sleep'],
  actions:{backup:{mode:'workflow',label:sentinel,steps:[{id:'prepare',actionId:'prepare',parameters:{token:sentinel}}],
    schedules:{nightly:{enabled:true,cron:'15 2 * * *',parameters:{secret:sentinel}}}},prepare:{mode:'command'}}};
const manifestPath=join(serviceRoot,'service.json');
await writeFile(manifestPath,JSON.stringify(manifest));
const reference=buildManagedWorkflowRegistry([{manifest,manifestPath,serviceRoot}]).workflows[0];
let calls=0, telemetryCalls=0;
const snapshot={
  serviceId:'@secretsbroker',apiVersion:'secretsbroker.local/v1',
  contractVersion:'service-lasso.secretsbroker.telemetry-preview.v1',
  outcome:'ready',generatedAt:new Date().toISOString(),
  counters:{operations:[{operation:'key_initialize',outcome:'ready',count:2}],
    policyDecisions:[],localApiAuthFailures:5,activeLockouts:1,
    providerStates:[{id:'local',state:'connected',outcome:'ready',count:1}],
    sourceStates:[],auditRecords:[]},
  safety:{lowCardinalityLabels:true,valueMaterialIncluded:false}
};
const server=createServer((req,res)=>{
  calls++;
  assert.equal(req.method,'GET');
  if(req.url==='/v1/telemetry'){
    assert.equal(req.headers['x-secretsbroker-token'],privateToken);
    assert.equal(req.headers.authorization,undefined);
    const reply=structuredClone(snapshot);
    reply.exporter={raw:sentinel};reply.signals=[privateToken];
    switch(++telemetryCalls){
      case 3:reply.safety.valueMaterialIncluded=true;break;
      case 4:reply.counters.operations[0].operation=sentinel;break;
      case 5:reply.counters.localApiAuthFailures=-1;break;
      case 6:reply.generatedAt='2026-02-31T00:00:00Z';break;
      case 7:reply.counters.raw=privateToken;break;
      case 8:res.end('{"serviceId":"unexpected",'+JSON.stringify(reply).slice(1));return;
    }
    res.end(JSON.stringify(reply));return;
  }
  assert.equal(req.url,'/v1/management/lifecycle/status');
  assert.equal(req.headers['x-secretsbroker-token'],privateToken);
  assert.equal(req.headers.authorization,undefined);
  if(calls===2){res.writeHead(307,{location:'/elsewhere'});res.end();return;}
  res.setHeader('content-type','application/json');
  res.end(JSON.stringify({serviceId:'@secretsbroker',outcome:'ready',key:{available:true,secretCount:3,keyId:sentinel},raw:privateToken}));
});
server.listen(0,'127.0.0.1');
await once(server,'listening');
const proc=spawn(join(bin,'lasso-gateway'),[workspace,catalog,join(bin,'lasso-process-custodian'),join(bin,'lasso-api')],{
  env:{PATH:'',SERVICE_LASSO_API_TOKEN:admin,LASSO_OBSERVER_TOKEN:observer,LASSO_MCP_READ_TOKEN:mcp,
    LASSO_BROKER_STATUS_TOKEN:privateToken,LASSO_BROKER_STATUS_TARGET:'tcp:'+server.address().port},
  stdio:['pipe','pipe','inherit']});
const exit=once(proc,'exit');
try{
  const lines=createInterface({input:proc.stdout});
  const [line]=await once(lines,'line',{signal:AbortSignal.timeout(10000)});
  const {api}=JSON.parse(line);
  const get=async(path,token,status)=>{
    const res=await fetch(api+path,{headers:{authorization:'Bearer '+token},signal:AbortSignal.timeout(8000)});
    const text=await res.text();
    for(const hidden of [root,sentinel,privateToken,observer,admin])assert.ok(!text.includes(hidden));
    assert.equal(res.status,status);
    return JSON.parse(text);
  };
  const registry='/api/workflows/registry', broker='/api/services/%40secretsbroker/lifecycle/status';
  for (const path of [registry,broker]) await get(path,observer,403);
  await get(broker+'?url=other',admin,404);
  assert.equal(calls,0);
  const {workflows}=await get(registry,admin,200);
  assert.equal(workflows.length,1);
  const [entry]=workflows;
  assert.equal(entry.id,reference.id);
  assert.equal(entry.checksum,reference.checksum);
  assert.equal(entry.steps[0].endpoint,reference.steps[0].endpoint);
  assert.equal(entry.source,undefined);
  assert.deepEqual((await get(broker,admin,200)).key,{available:true,secretCount:3});
  await get(broker,admin,503);
  assert.equal(calls,2);
  const telemetry='/api/services/%40secretsbroker/operations/telemetry';
  await get(telemetry,mcp,401); // MCP credentials are not accepted on REST.
  await get(telemetry,key(),401);
  await get(telemetry+'?url=other',observer,404);
  assert.equal(calls,2);
  assert.deepEqual(await get(telemetry,observer,200),snapshot);
  assert.deepEqual(await get('/api/services/@secretsbroker/operations/telemetry',admin,200),snapshot);
  for(let i=0;i<6;i++)await get(telemetry,observer,503);
  assert.equal(telemetryCalls,8);
  assert.deepEqual(await get(telemetry,observer,200),snapshot);
  console.log('PASS Broker telemetry metadata, role, malformed and recovery checks');
  console.log('PASS managed workflow identity, private Broker read, observer denial, path and payload filtering');
}finally{
  server.close();
  proc.stdin.end();
  const [code]=await exit;
  assert.equal(code,0);
  await rm(root,{recursive:true,force:true});
}
