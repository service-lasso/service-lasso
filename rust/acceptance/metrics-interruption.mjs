// Only this generated gateway is interrupted; no PID-based process adoption.
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { join } from 'node:path';
import { runSetupAcceptance } from './setup.mjs';
const result=await runSetupAcceptance(process.argv[2],{
 supervisedInitialized:true,
  onInitialized: async ({api,observer,admin,root,interruptGateway}) => {
    const login=await fetch(api+'/api/runtime/auth/local',{method:'POST',headers:{'content-type':'application/json',origin:api},body:JSON.stringify({method:'token',token:admin})}); assert.equal(login.status,200);
    const token=(await login.json()).session.token;
    const start=await fetch(api+'/api/services/demo/start',{method:'POST',headers:{'content-type':'application/json','x-service-lasso-admin-token':token,origin:api},body:JSON.stringify({confirm:true})}); assert.equal(start.status,200);
    let read=await fetch(api+'/api/metrics',{headers:{authorization:'Bearer '+observer}}); assert.equal(read.status,200);
    const row=(await read.json()).services.find(x=>x.serviceId==='demo'); const epoch=row.provenance.epoch; assert.equal(row.process.launchCount,1);
    api=await interruptGateway();
    read=await fetch(api+'/api/metrics',{headers:{authorization:'Bearer '+observer}}); assert.equal(read.status,503); assert.equal((await read.json()).source.reason,'source_unavailable');
    const docs=JSON.parse(await readFile(join(root,'.service-lasso/native-state/state.json'))).documents;
    assert.equal(docs['lifecycle-v1'].metricsEpoch,epoch); assert.equal(docs['service-metrics-v1'].services.demo.fault,'interrupted');
  },
});
console.log(JSON.stringify({suite:'metrics-interruption',ok:result.ok,qualified:false,failures:result.failures})); process.exitCode=Number(!result.ok);
