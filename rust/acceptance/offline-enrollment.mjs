// Generated trial owned by operator-profile.mjs. Never log private files or process output.
import {isDeepStrictEqual} from "node:util";
import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {spawnSync} from 'node:child_process';
import {join} from 'node:path';
import {readdir,lstat,readFile,rename,symlink,unlink,writeFile} from 'node:fs/promises';

async function inventory(root){
  const rows=[];
  for(const name of (await readdir(root)).sort()){
    const path=join(root,name);
    const m=await lstat(path,{bigint:true});
    const data=m.isFile()?createHash('sha256').update(await readFile(path)).digest('hex')
      :m.isDirectory()?await inventory(path):null;
    rows.push([name,m.dev,m.ino,m.mode,m.mtimeNs,data]);
  }
  return rows;
}

export async function inspectOperator(bin,root,pending){
  const service=join(root,'.service-lasso');
  const base=join(service,'native-state');
  const state=join(base,'state.json');
  const generation=JSON.parse(await readFile(state)).generation;
  const probe=async (allowed,path=root)=>{
    const before=await inventory(path);
    const result=spawnSync(join(bin,'lasso-gateway'),['--inspect-enrolled-operator',path],
      {env:{PATH:''},timeout:10000,maxBuffer:1024,encoding:'utf8'});
    assert.ok(isDeepStrictEqual(await inventory(path),before),"inspection changed generated state");
    assert.equal(result.status,allowed?0:1);
    assert.ok(result.stderr===(allowed?'':'Error: operator enrollment refused\n'));
    if(allowed)assert.ok(result.stdout===JSON.stringify({generation,scope:'enrolled-operator-v1',selectionAuthorized:false})+'\n'
      ||result.stdout===JSON.stringify({scope:'enrolled-operator-v1',generation,selectionAuthorized:false})+'\n');
    else assert.ok(result.stdout==='');
  };
  await probe(!pending);
  if(pending)return;
  const moved=root+'-moved';
  await rename(root,moved);
  try{await probe(false,moved);}finally{await rename(moved,root);}
  const auth=join(service,'local-operator-auth.json');
  const held=root+'-held';
  await rename(auth,held);
  await probe(false);
  await symlink(held,auth);
  await probe(false);
  await unlink(auth);
  await rename(held,auth);
  for(const path of [join(base,'journal.json'),join(base,'candidate.json'),join(base,'accepted.tmp'),
      join(service,'local-operator-auth.pending'),join(service,'local-operator-first-run.json')]){
    await writeFile(path,'{}',{flag:'wx',mode:0o600});
    await probe(false);
    await unlink(path);
  }
  const paths=[state,join(base,'accepted.json')];
  const prior=await Promise.all(paths.map(path=>readFile(path)));
  const wrong=JSON.parse(prior[0]);
  wrong.documents['broker-enrollment'].metadata='a'.repeat(64);
  for(const path of paths)await writeFile(path,JSON.stringify(wrong));
  await probe(false);
  for(const [index,path] of paths.entries())await writeFile(path,prior[index]);
  await probe(true);
}
