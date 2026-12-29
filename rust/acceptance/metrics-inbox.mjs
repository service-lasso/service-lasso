// Trusted generated callback proof; no public Inbox write interface is added.
import assert from 'node:assert/strict';
import { mkdir, readFile, rm, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { tmpdir } from 'node:os';
import { spawnSync } from 'node:child_process';
import { runSetupAcceptance } from './setup.mjs';
const bin=process.argv[2]; let epoch;
function run(root,catalog,mode,env={}) {
  const result=spawnSync(join(bin,'examples/metrics-inbox'),[root,catalog,join(bin,'lasso-process-custodian'),mode],{env:{PATH:'',TMPDIR:tmpdir(),...env},encoding:'utf8',timeout:30000,maxBuffer:8192});
  if(result.status!==0) console.error(`trusted ${mode} callback failed: status=${result.status} error=${result.stderr.trim()}`);
  assert.equal(result.status,0,`trusted ${mode} callback failed`);
  return result.stdout.trim();
}
async function counts(api, token, expectedStatus=200) {
  const response=await fetch(api+'/api/operator/inbox/counts?view=home',{
    headers:token?{authorization:'Bearer '+token}:{},signal:AbortSignal.timeout(10000),
  });
  const text=await response.text();
  assert.equal(response.status,expectedStatus);
  if(token) assert.ok(!text.includes(token));
  assert.ok(!text.includes('native-inbox:producer-observation'));
  return JSON.parse(text);
}
const result=await runSetupAcceptance(bin,{
  onInitialized: async ({api,admin,observer,lifecycle,root}) => {
    for(const token of [admin,observer]) {
      const value=await counts(api,token);
      assert.equal(value.inbox.counts.total,0);
      assert.ok(!JSON.stringify(value).includes(root));
    }
    await counts(api,null,401);
    await counts(api,lifecycle,401);
  },
  onCatalog: async ({catalog,root}) => {run(root,catalog,'fresh');},
  onStopped: async ({root,catalog,brokerIdentity}) => {
    const demo=JSON.parse(await readFile(join(catalog,'demo/service.json')));
    const created=[];
    try {
      for(let n=0;n<256;n++) {
        const id='capacity'+n, dir=join(catalog,id); await mkdir(dir); created.push(dir);
        await writeFile(join(dir,'service.json'),JSON.stringify({...demo,id,name:id}));
      }
      run(root,catalog,'capacity',brokerIdentity);
    } finally {for(const dir of created) await rm(dir,{recursive:true,force:true});}
    epoch=JSON.parse(run(root,catalog,'enrolled',brokerIdentity));
    assert.match(epoch,/^[0-9a-f]{64}$/);
  },
  onRestart: async ({api,observer,admin}) => {
    const observed=await counts(api,observer);
    assert.equal(observed.inbox.counts.total,1);
    assert.equal(observed.inbox.counts.read,1);
    assert.deepEqual(await counts(api,admin),observed);
    const response=await fetch(api+'/api/metrics',{headers:{authorization:'Bearer '+observer}});
    assert.equal(response.status,200);
    const row=(await response.json()).services.find(value=>value.serviceId==='demo');
    assert.equal(row.provenance.epoch,epoch); assert.equal(row.process.launchCount,0);
  },
});
console.log(JSON.stringify({suite:'metrics-inbox-joint',ok:result.ok,qualified:false,failures:result.failures}));
process.exitCode=Number(!result.ok);
