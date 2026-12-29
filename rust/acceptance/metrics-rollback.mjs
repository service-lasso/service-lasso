// Isolated generated workspace only. Restore the complete pre-write snapshot.
import assert from 'node:assert/strict';
import { cp, readFile, rename, rm } from 'node:fs/promises';
import { join, dirname, isAbsolute } from 'node:path';
import { spawnSync } from 'node:child_process';
import { runSetupAcceptance, executable, privateEnv } from './setup.mjs';
import { fixture } from './http-fixtures.mjs';
const [bin, prior] = process.argv.slice(2);
assert.ok(isAbsolute(bin ?? '') && isAbsolute(prior ?? '') && bin !== prior);
let pristine;
const result = await runSetupAcceptance(bin, {
  supervisedInitialized: true,
  onBeforeInitialized: async ({root}) => {
    const source=join(root,'.service-lasso/native-state');
    pristine=join(dirname(root),'metrics-pristine-snapshot');
    await cp(source, pristine, {recursive:true,errorOnExist:true,force:false});
  },
  onInitialized: async ({api, admin}) => {
    const login=await fetch(api+'/api/runtime/auth/local',{method:'POST',headers:{'content-type':'application/json',origin:api},body:JSON.stringify({method:'token',token:admin})});
    assert.equal(login.status,200);
    const token=(await login.json()).session.token;
    for (const action of ['start','stop']) {
      const res=await fetch(api+'/api/services/demo/'+action,{method:'POST',headers:{'content-type':'application/json','x-service-lasso-admin-token':token,origin:api},body:JSON.stringify({confirm:true})});
      assert.equal(res.status,200);
    }
  },
  onStopped: async ({root,catalog,admin,observer,brokerIdentity}) => {
    const state=join(root,'.service-lasso/native-state');
    const settled=await readFile(join(state,'state.json'));
    const doc=JSON.parse(settled).documents;
    assert.match(doc['lifecycle-v1'].metricsEpoch,/^[0-9a-f]{64}$/);
    assert.equal(doc['service-metrics-v1'].services.demo.launchCount,1);
    const args=[root,catalog,executable(prior,'lasso-process-custodian'),executable(prior,'lasso-api')];
    const env={...privateEnv(),SERVICE_LASSO_API_TOKEN:admin,LASSO_OBSERVER_TOKEN:observer,LASSO_BROKER_WORKSPACE:'1',...brokerIdentity};
    const rejected=spawnSync(executable(prior,'lasso-gateway'),args,{env,timeout:20000,maxBuffer:8192});
    assert.ok(!rejected.error && rejected.status===1 && rejected.signal===null);
    assert.deepEqual(await readFile(join(state,'state.json')),settled);
    const retained=join(dirname(root),'metrics-newer-retained');
    await rename(state,retained);
    let owner, closed=false;
    try {
      await cp(pristine,state,{recursive:true,errorOnExist:true,force:false});
      owner=fixture(executable(prior,'lasso-gateway'),args,env);
      const api=await owner.ready;
      const read=await fetch(api+'/api/metrics',{headers:{authorization:'Bearer '+observer}});
      assert.equal(read.status,503);
    } finally {
      if (owner) closed=await owner.close();
      else closed=true;
      if (closed) {
        await rm(state,{recursive:true,force:true});
        await rename(retained,state);
      }
    }
    assert.equal(closed,true,'prior gateway teardown unconfirmed; retained both snapshots');
    assert.deepEqual(await readFile(join(state,'state.json')),settled);
  },
});
console.log(JSON.stringify({suite:'metrics-previous-reader',ok:result.ok,qualified:false,previous:'bec9ecf842aeb8dfa947bad3a93762b5c250938c'}));
process.exitCode=Number(!result.ok);
