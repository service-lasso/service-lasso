import test from 'node:test';
import assert from 'node:assert/strict';
import path from 'node:path';
import {mkdtemp,rm,writeFile,appendFile} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {createQueryStream} from './windows-query-stream.mjs';
test('serial query stream emits only complete validated rows with stable grouping',async()=>{
 const owned=await mkdtemp(path.join(tmpdir(),'lasso-query-stream-'));
 try{
  const a=path.join(owned,'a'.repeat(32)+'.jsonl'),b=path.join(owned,'b'.repeat(32)+'.jsonl'),emitted=[];
  const row={subject:'root',imageClass:'managed_launcher',query:'ok',heldHandleState:'still_active_or_259',architecture:'same'};
  const stream=createQueryStream(owned,value=>emitted.push(value),()=>5);
  await writeFile(a,JSON.stringify(row));await stream.drain();assert.equal(emitted.length,0);assert.equal(stream.rootSeen,false);assert.equal(stream.incomplete,true);
  await appendFile(a,'\n');await writeFile(b,JSON.stringify({...row,subject:'descendant',query:'command_partial_copy'})+'\n');await stream.drain();await stream.drain();
  assert.equal(stream.rootSeen,true);assert.equal(stream.rowCount,2);assert.equal(stream.incomplete,false);assert.deepEqual(emitted.map(x=>[x.invocation,x.ordinal,x.row.query]),[[1,1,'ok'],[2,1,'command_partial_copy']]);
  await appendFile(a,JSON.stringify({...row,extra:'PRIVATE_SENTINEL'})+'\n');await assert.rejects(stream.drain(),/invalid observation schema/);assert.equal(JSON.stringify(emitted).includes('PRIVATE_SENTINEL'),false);
 }finally{await rm(owned,{recursive:true,force:true});}
});
