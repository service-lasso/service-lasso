// Isolated generated workspace only. Restore the complete pre-write snapshot.
import assert from 'node:assert/strict';
import { appendFile, cp, readFile, readdir, rename, rm } from 'node:fs/promises';
import { createHash } from 'node:crypto';
import { join, dirname, isAbsolute } from 'node:path';
import { spawnSync } from 'node:child_process';
import { runSetupAcceptance, executable, privateEnv } from './setup.mjs';
import { fixture } from './http-fixtures.mjs';
const [bin, prior] = process.argv.slice(2);
assert.ok(isAbsolute(bin ?? '') && isAbsolute(prior ?? '') && bin !== prior);
// Include all directories and file bytes, including lock files. A live lock is not
// inferred from bytes: both comparisons occur after the owned process exits.
async function treeSnapshot(root) {
  const entries=[];
  async function visit(dir, relative='') {
    for (const entry of (await readdir(dir,{withFileTypes:true})).sort((a,b)=>a.name.localeCompare(b.name))) {
      const path=join(dir,entry.name), name=relative ? `${relative}/${entry.name}` : entry.name;
      if (entry.isDirectory()) { entries.push([name,'directory']); await visit(path,name); }
      else if (entry.isFile()) entries.push([name,'file',createHash('sha256').update(await readFile(path)).digest('hex')]);
      else throw new Error('unexpected non-regular snapshot member');
    }
  }
  await visit(root);
  return entries;
}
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
    const snapshot=await treeSnapshot(state);
    // Prove the comparison detects changes outside state.json without touching
    // either retained snapshot or the actual workspace.
    const control=join(dirname(root),'metrics-snapshot-control');
    await cp(state,control,{recursive:true,errorOnExist:true,force:false});
    try {
      const member=snapshot.find(([name,kind])=>kind==='file' && name!=='state.json');
      assert.ok(member, 'expected a non-state snapshot file for mutation control');
      await appendFile(join(control,...member[0].split('/')), 'controlled mutation');
      assert.notDeepEqual(await treeSnapshot(control),snapshot);
    } finally { await rm(control,{recursive:true,force:true}); }
    const args=[root,catalog,executable(prior,'lasso-process-custodian'),executable(prior,'lasso-api')];
    const env={...privateEnv(),SERVICE_LASSO_API_TOKEN:admin,LASSO_OBSERVER_TOKEN:observer,LASSO_BROKER_WORKSPACE:'1',...brokerIdentity};
    const rejected=spawnSync(executable(prior,'lasso-gateway'),args,{env,timeout:20000,maxBuffer:8192});
    assert.ok(!rejected.error && rejected.status===1 && rejected.signal===null);
    assert.deepEqual(await treeSnapshot(state),snapshot);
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
    assert.deepEqual(await treeSnapshot(state),snapshot);
  },
});
console.log(JSON.stringify({suite:'metrics-previous-reader',ok:result.ok,qualified:false,previous:'bec9ecf842aeb8dfa947bad3a93762b5c250938c'}));
process.exitCode=Number(!result.ok);
