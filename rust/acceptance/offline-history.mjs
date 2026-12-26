import {spawnSync} from 'node:child_process';
import {readFile,writeFile} from 'node:fs/promises';
import {join} from 'node:path';
import assert from 'node:assert/strict';
import {inventory} from './offline-accounting.mjs';

// Only called by the owner of this disposable stopped fixture.
export async function checkHistory(bin,work,inbox){
  const base=join(work,'.service-lasso/native-state');
  const paths=['state.json','accepted.json'].map(name=>join(base,name));
  const original=await Promise.all(paths.map(path=>readFile(path)));
  const state=JSON.parse(original[0]);
  assert.deepEqual(state,JSON.parse(original[1]));
  async function probe(ok){
    const before=await inventory(base);
    const p=spawnSync(join(bin,'lasso-gateway'),['--inspect-stopped-history',work],
      {env:{PATH:''},encoding:'utf8',timeout:10000,maxBuffer:4096});
    assert.deepEqual(await inventory(base),before);
    assert.equal(p.status,ok?0:1,p.stderr);
    if(ok){
      assert.equal(p.stderr,'');
      assert.deepEqual(JSON.parse(p.stdout),{scope:'operator-workflow-command-doctor-update-accounting-history-v6',
        generation:state.generation,minimumReaderVersion:state.minimumReaderVersion??1,
        queuePresent:!!state.documents['lifecycle-v1'].queue,metricsPresent:!!state.documents['service-metrics-v1'],selectionAuthorized:false});
    }else{
      assert.equal(p.stdout,'');
      assert.equal(p.stderr.trim(),'Error: history refused');
    }
  }
  await probe(true);
  if(!inbox)return;
  const life='lifecycle-v1',counts='operator-inbox-v1',detail='operator-inbox-details-v1';
  assert.ok(state.documents[counts].items.some(bucket=>Object.keys(bucket).length));
  const bad=[
    d=>d[life].inbox_epoch='unknown',d=>delete d[life].inbox_epoch,
    d=>delete d[counts],d=>d[counts].capacityExceeded=true,
    d=>d[detail]={},d=>d[detail]={'0':[0,null,'service','error','service']},
    d=>d[life].audit.pop()
  ];
  try{
    for(const change of bad){
      const altered=structuredClone(state);
      change(altered.documents);
      for(const path of paths)await writeFile(path,JSON.stringify(altered));
      await probe(false);
    }
  }finally{
    for(const [i,path] of paths.entries())await writeFile(path,original[i]);
  }
  await probe(true);
}
