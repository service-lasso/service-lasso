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
const admin=key(), observer=key(), privateToken=key(), sentinel=key();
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
let calls=0;
const server=createServer((req,res)=>{
  calls++;
  assert.equal(req.method,'GET');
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
  env:{PATH:'',SERVICE_LASSO_API_TOKEN:admin,LASSO_OBSERVER_TOKEN:observer,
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
  console.log('PASS managed workflow identity, private Broker read, observer denial, path and payload filtering');
}finally{
  server.close();
  proc.stdin.end();
  const [code]=await exit;
  assert.equal(code,0);
  await rm(root,{recursive:true,force:true});
}
