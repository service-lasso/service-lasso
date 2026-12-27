// Controlled generated root only. Never submit a live workspace to a test reader.
import assert from 'node:assert/strict';
import {spawnSync} from 'node:child_process';
import {readFile,readdir,writeFile} from 'node:fs/promises';
import {createHash} from 'node:crypto';
import {join} from 'node:path';

async function tree(folder){
  const files=[];
  for(const entry of await readdir(folder,{withFileTypes:true})){
    const path=join(folder,entry.name);
    assert.ok(!entry.isSymbolicLink());
    files.push([path,entry.isDirectory()?await tree(path):createHash('sha256').update(await readFile(path)).digest('hex')]);
  }
  return files.sort(([a],[b])=>a.localeCompare(b));
}

export async function probeUpdates(bin,work){
  const paths=['state.json','accepted.json'].map(name=>join(work,'.service-lasso/native-state',name));
  const original=await Promise.all(paths.map(path=>readFile(path)));
  const state=JSON.parse(original[0]);
  assert.deepEqual(JSON.parse(original[1]),state);
  const probe=async allowed=>{
    const before=await tree(work);
    const p=spawnSync(join(bin,'lasso-gateway'),['--inspect-settled-updates',work],
      {env:{PATH:''},timeout:10000,encoding:'utf8',maxBuffer:4096});
    assert.deepEqual(await tree(work),before);
    assert.equal(p.status,allowed?0:1);
    if(allowed){
      assert.equal(p.stderr,'');
      assert.deepEqual(JSON.parse(p.stdout),{scope:'operator-workflow-command-doctor-update-v4',
        generation:state.generation,minimumReaderVersion:1,selectionAuthorized:false});
    }else{
      assert.equal(p.stdout,'');
      assert.equal(p.stderr.trim(),'Error: update journal refused');
    }
  };
  await probe(true);
  for(const tag of ['release/v1','pinned']){
    const altered=structuredClone(state);
    const baseline=altered.documents['service-release-snapshots-v1'].pinned.previous;
    assert.equal(baseline.baseline,true);
    baseline.candidate.tag=tag;
    for(const path of paths)await writeFile(path,JSON.stringify(altered));
    await probe(true);
  }
  const changes=[
    d=>{d['service-release-snapshots-v1'].pinned.previous.candidate.tag='stable';},
    d=>{d['service-release-snapshots-v1'].pinned.previous.candidate.tag='latest';},
    d=>{d['service-releases-v1'].pinned.active.tag='release/v1';},
    ...['prepared','stopped','installed','restarting','uncertain','unknown'].map(phase=>d=>{
      const row=Object.values(d['managed-updates-v1']).find(r=>r.phase==='succeeded');
      assert.ok(row);row.phase=phase;
    }),
    d=>{d['service-releases-v1'].pinned.staged=true;},
    d=>{d['service-releases-v1'].pinned.active.tag='latest';},
    d=>{d['service-release-snapshots-v1'].pinned.current.content='bad';},
    d=>{d['service-release-snapshots-v1'].pinned.previous=d['service-release-snapshots-v1'].pinned.current;},
    d=>{d['service-release-snapshots-v1'].pinned.manifest='a'.repeat(64);},
    d=>{delete d['service-release-snapshots-v1'];},
    d=>{delete d['service-releases-v1'];},
    d=>{d['lifecycle-v1'].installed.pinned='b'.repeat(64);}
  ];
  for(const change of changes){
    const altered=structuredClone(state);
    change(altered.documents);
    for(const path of paths)await writeFile(path,JSON.stringify(altered));
    await probe(false);
  }
  for(const [i,path] of paths.entries())await writeFile(path,original[i]);
  await probe(true);
  console.log(JSON.stringify({offlineUpdate:true,baselineTags:2,refusals:changes.length,selectionAuthorized:false}));
}
