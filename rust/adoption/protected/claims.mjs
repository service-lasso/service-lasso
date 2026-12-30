// Generated, stopped protected fixture only. Private lookups travel over stdin.
import assert from 'node:assert/strict';
import {readFile,writeFile,readdir} from 'node:fs/promises';
import {join} from 'node:path';

export async function checkClaims({root,native,members,digest}){
  const ledger='workspace/.service-lasso/mcp/operations.json';
  const receipt=Object.keys(members).find(n=>n.includes('/mcp/idempotency/'));
  const inventory=join(root,'INVENTORY.json'), original=await readFile(inventory);
  const rows=JSON.parse(await readFile(join(root,ledger))).payload.operations;
  const exact=()=>{
    for(const row of rows){
      const query=Object.fromEntries(['guardedExecutionId','actorId','clientId','action',
        'targetIds','requestFingerprint'].map(key=>[key,row[key]]));
      const lookup=(input,state)=>assert.deepEqual(native('lookup',0,JSON.stringify(input)),{state,dispatch:false});
      lookup(query,row.status==='running'?'interrupted':'completed');
      lookup({...query,extra:true},"conflict");
      for(const key of Object.keys(query))
        lookup({...query,[key]:key==='targetIds'?['different']:digest('different-'+key)},'conflict');
    }
  };
  exact();
  for(const [name,mutations] of [
    [ledger,[
      (a,b)=>{a.operationId=b.operationId;},(a,b)=>{a.correlationId=b.correlationId;},
      (a,b)=>{a.guardedExecutionId=b.guardedExecutionId;},a=>{a.requestFingerprint=null;},
      a=>{a.pendingTerminal={};},a=>{a.outcome='succeeded';},(_,b)=>{b.outcome='failed';},
      (_,b)=>{b.actorId='changed';},(_,b)=>{b.targetIds=['different'];},
    ]],
    [receipt,[
      r=>{r.keyId='foreign';},r=>{r.clientId='other';},r=>{r.pendingResponse={};},
      r=>{r.response.correlationId='foreign';},r=>{r.response.idempotency.replayed=true;},
      r=>{r.response.preflight.targets=[];},r=>{r.response.ok=false;},
    ]],
  ]){
    const file=join(root,name),bytes=await readFile(file);
    try{
      for(const mutate of mutations){
        const record=JSON.parse(bytes),p=record.payload;
        if(name===ledger)mutate(p.operations.find(o=>o.status==='running'),p.operations.find(o=>o.status==='succeeded'));
        else mutate(p);
        const changed=JSON.stringify(record);
        await writeFile(file,changed);
        await writeFile(inventory,JSON.stringify({version:1,members:{...members,[name]:digest(changed)}}));
        const denied=native('preflight',1);
        assert.match(denied.stderr,/unsupported or unsafe protected input/);
        const snapshot=native('snapshot',1);
        assert.match(snapshot.stderr,/unsupported or unsafe protected input/);
        const names=await readdir(root);
        assert.ok(!names.includes('return-staged') && !names.includes('return-protected'));
        assert.deepEqual(await readFile(file),Buffer.from(changed));
      }
    }finally{
      await writeFile(file,bytes);
      await writeFile(inventory,original);
    }
    native();
  }
  return exact;
}
