// Controlled edits only to private generated originals. No user root input.
import assert from 'node:assert/strict';
import {readFile,writeFile,unlink} from 'node:fs/promises';
import path from 'node:path';

export async function challengeHistory({root,members,digest,refuse,native,readAuditEvents}){
  const inventory=path.join(root,'INVENTORY.json'), manifest=await readFile(inventory);
  const workspaceRoot=path.join(root,'workspace');
  async function challenge(member,change,verify){
    const target=path.join(root,member), original=await readFile(target);
    const bytes=change(original);
    assert.ok(!original.equals(bytes));
    const replacement={...members};
    try{
      if(bytes.length){
        await writeFile(target,bytes);
        replacement[member]=digest(bytes);
      }else{
        await unlink(target);
        delete replacement[member];
      }
      await writeFile(inventory,JSON.stringify({version:1,members:replacement}));
      if(verify)await verify();
      await refuse();
    }finally{
      await writeFile(target,original,{mode:0o600});
      await writeFile(inventory,manifest);
    }
    native();
  }
  const state='services/protected-demo/.state/', mcp='workspace/.service-lasso/mcp/';
  for(const [member,edit] of [
    [state+'recovery.json',x=>x.events[0].serviceId='foreign'],
    [state+'recovery.json',x=>x.events[0].ok=true],
    [state+'recovery.json',x=>x.events[0].at='invalid'],
    [state+'action-runs.json',x=>x[0].runId+='-other'],
    [state+'action-runs.json',x=>x[0].status='failed'],
    [state+'action-runs.json',x=>x[0].actionId='changed'],
    [mcp+'guarded-actions.json',x=>x.payload.confirmations[0].status='issued'],
    [mcp+'guarded-actions.json',x=>x.payload.confirmations[0].correlationId+='-other'],
    [mcp+'guarded-actions.json',x=>x.payload.confirmations[0].actorId+='-other'],
    [mcp+'guarded-actions.json',x=>x.payload.confirmations[0].parameters.stepId='changed'],
    [mcp+'operations.json',x=>x.payload.operations.find(o=>o.status==='running').clientId+='-other'],
    [mcp+'operations.json',x=>x.payload.operations.find(o=>o.status==='succeeded').operationId='mcp-operation-00000000-0000-4000-8000-000000000001'],
  ]){
    await challenge(member,bytes=>{
      const row=JSON.parse(bytes);edit(row);return Buffer.from(JSON.stringify(row));
    });
  }
  const last=Object.keys(members).filter(k=>k.startsWith('workspace/.service-lasso/audit/runtime/')).sort().at(-1);
  await challenge(last,bytes=>{
    const lines=bytes.toString().trimEnd().split('\n');
    assert.equal(JSON.parse(lines.pop()).action,'mcp.operation.started');
    return Buffer.from(lines.length?lines.join('\n')+'\n':'');
  },async()=>{
    // A genuine prefix still passes chain verification but lacks a recorded operation.
    const audit=await readAuditEvents({workspaceRoot});
    assert.equal(audit.chainStatus,'verified');
    assert.equal(audit.events.length,7);
  });
}
