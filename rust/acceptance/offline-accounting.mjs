// Called only on generated acceptance workspaces, never from product input.
import assert from 'node:assert/strict';
import {spawnSync} from 'node:child_process';
import {readFile,readdir,writeFile} from 'node:fs/promises';
import {createHash} from 'node:crypto';
import {join} from 'node:path';

export async function inventory(folder){
  const files=[];
  for(const entry of await readdir(folder,{withFileTypes:true})){
    const path=join(folder,entry.name);
    assert.ok(entry.isDirectory()||entry.isFile());
    files.push([entry.name,entry.isDirectory()?await inventory(path):createHash('sha256').update(await readFile(path)).digest('hex')]);
  }
  return files.sort(([a],[b])=>a.localeCompare(b));
}

function inspect(bin,work){
  return spawnSync(join(bin,'lasso-gateway'),['--inspect-stopped-accounting',work],
    {env:{PATH:''},timeout:10000,encoding:'utf8',maxBuffer:4096});
}

export function refuseLive(bin,work){
  const p=inspect(bin,work);
  assert.equal(p.status,1);
  assert.equal(p.stdout,'');
  assert.equal(p.stderr.trim(),'Error: workspace journal refused');
}

export async function accounting(bin,work,kind,previous){
  const base=join(work,'.service-lasso/native-state');
  const paths=['state.json','accepted.json'].map(name=>join(base,name));
  const original=await Promise.all(paths.map(path=>readFile(path)));
  const state=JSON.parse(original[0]);
  assert.deepEqual(JSON.parse(original[1]),state);
  const life='lifecycle-v1',metrics='service-metrics-v1';
  const saved=state.documents[life];
  const measured=kind==='metrics';
  if(measured)assert.ok(state.documents[metrics].services.demo.launchCount>0);
  else assert.ok(saved.queue.items.length && saved.queue.acknowledgementHistory.length);
  async function probe(ok){
    const before=await inventory(base);
    const p=inspect(bin,work);
    assert.deepEqual(await inventory(base),before);
    assert.equal(p.status,ok?0:1,p.stderr);
    if(ok){
      assert.equal(p.stderr,'');
      assert.deepEqual(JSON.parse(p.stdout),{scope:'operator-workflow-command-doctor-update-accounting-v5',
        generation:state.generation,minimumReaderVersion:state.minimumReaderVersion??1,
        metricsPresent:measured,queuePresent:!!saved.queue,selectionAuthorized:false});
    }else{
      assert.equal(p.stdout,'');
      assert.equal(p.stderr.trim(),'Error: accounting refused');
    }
  }
  await probe(true);
  if(previous){
    const before=await inventory(base);
    const p=inspect(previous,work);
    assert.equal(p.status,1);
    assert.equal(p.stdout,'');
    assert.deepEqual(await inventory(base),before);
  }
  const mutations=[
    d=>d[life].phase='stopping', d=>d[life].desired=['demo'],
    d=>d[life].pending='demo', d=>d[life].owners={demo:42},
    d=>d[life].queue=null, d=>d[life].metricsEpoch='0'.repeat(64),
    ...(measured?[
      d=>delete d[metrics], d=>delete d[life].metricsEpoch,
      d=>d[metrics].services.demo.pendingRestart=true,
      d=>d[metrics].services.demo.fault='interrupted',
      d=>d[metrics].version=2,
      d=>d[metrics].services={},
      d=>delete d[metrics].services.demo,
      d=>d[life].launches.demo++,
      d=>delete d[life].launches.demo,
      d=>{delete d[life].metricsEpoch;delete d[metrics];}
    ]:[
      d=>d[life].queue.items[0].status='unknown',
      d=>d[life].queue.items.push(d[life].queue.items[0]),
      d=>d[life].queue.acknowledgementHistory[0].itemId='missing',
      d=>d[metrics]={version:1,state:'pristine'}
    ])
  ];
  try{
    for(const change of mutations){
      const altered=structuredClone(state);
      change(altered.documents);
      for(const path of paths)await writeFile(path,JSON.stringify(altered));
      await probe(false);
    }
  }finally{
    for(const [i,path] of paths.entries())await writeFile(path,original[i]);
  }
  await probe(true);
  console.error(JSON.stringify({stoppedAccounting:kind,refusals:mutations.length,
    previousRefused:!!previous,selectionAuthorized:false}));
}
