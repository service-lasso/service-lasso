// Only the generated demo workspace passed by runSetupAcceptance is eligible.
import assert from 'node:assert/strict';

export async function ownedLifecycle({api,admin}, priorEpoch, populated=true, afterLogin=false, checkpoint=()=>{}){
  const origin=new URL(api);
  assert.equal(origin.protocol,'http:');
  assert.equal(origin.hostname,'127.0.0.1');
  const call=async(path,method='GET')=>{
    const r=await fetch(new URL(path,origin),{
      method,signal:AbortSignal.timeout(10000),redirect:'error',
      headers:{authorization:'Bearer '+admin,'content-type':'application/json'},
      body:method==='POST'?JSON.stringify({confirm:true}):undefined
    });
    return {status:r.status,body:await r.json()};
  };
  if(priorEpoch===undefined && !afterLogin){
    checkpoint('pristine-metrics');
    const pristine=await call('/api/metrics');
    checkpoint('pristine-metrics',pristine);
    assert.equal(pristine.status,503);
    assert.equal(pristine.body.error,'observability_source_unavailable');
    assert.equal(pristine.body.code,'observability_source_unavailable');
    assert.equal(pristine.body.source.kind,'lifetime-metrics');
    assert.equal(pristine.body.source.available,false);
    assert.equal(pristine.body.source.reason,'producer_uninitialized');
    if(!populated)return undefined;
    for(const action of ['start','stop']){
      checkpoint('demo-'+action);
      const result=await call('/api/services/demo/'+action,'POST');
      assert.equal(result.status,200,action);
    }
  }
  checkpoint('native-metrics');
  const metrics=await call('/api/metrics');
  assert.equal(metrics.status,200);
  assert.equal(metrics.body.services.length,1);
  const row=metrics.body.services[0];
  assert.equal(row.serviceId,'demo');
  assert.equal(row.provenance.source,'native-lifetime-v1');
  const epoch=row.provenance.epoch;
  assert.match(epoch,/^[a-f0-9]{64}$/);
  if(priorEpoch!==undefined)assert.ok(epoch===priorEpoch,'metrics epoch changed');
  assert.equal(row.process.launchCount,populated?1:0);
  assert.equal(row.process.stopCount,populated?1:0);
  assert.equal(row.process.running,false);
  return epoch;
}

// Count only verified login outcomes; callers read these from the generated workspace.
export function verifyLoginAudit(before, after, reauthenticated=false){
  const accepted=before?.accepted ?? 0, denied=before?.denied ?? 0;
  assert.ok(Number.isSafeInteger(accepted)&&accepted>=0);
  assert.ok(Number.isSafeInteger(denied)&&denied>=0);
  assert.equal(after?.accepted,accepted+(reauthenticated?2:1));
  assert.equal(after?.denied,denied+1);
}
