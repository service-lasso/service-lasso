import test from 'node:test';import assert from 'node:assert/strict';import path from 'node:path';
import {mkdtemp,rm,writeFile,appendFile} from 'node:fs/promises';import {tmpdir} from 'node:os';
import {createAttemptStream} from './attempt-stream.mjs';
test('manual stream emits only complete closed records without private namespaces',async()=>{
 const dir=await mkdtemp(path.join(tmpdir(),'lasso-attempt-stream-'));
 try{
  const ns='a'.repeat(32),file=path.join(dir,`${ns}-attempt-1-1.json`),rows=[];
  const stream=createAttemptStream(dir,'health',row=>rows.push(row),()=>17);
  const row={kind:'windows-tree-completed-partial',inspection:1,attempt:1,phase:'initial_tree_inspection',reason:'descendant_command_partial_copy',held:'still_active_or_259',architecture:'same',namespace:ns};
  await writeFile(file,JSON.stringify(row));await stream.drain();assert.equal(stream.incomplete,true);assert.equal(rows.length,0);
  await appendFile(file,'\n');await stream.drain();await stream.drain();assert.equal(stream.incomplete,false);assert.equal(rows.length,1);assert.equal(rows[0].worker,1);assert.equal('namespace' in rows[0],false);assert.equal(JSON.stringify(rows).includes(ns),false);
  const malformed={...row,inspection:2,namespace:'b'.repeat(32),extra:'PRIVATE_SENTINEL'};await writeFile(path.join(dir,`${malformed.namespace}-attempt-2-1.json`),JSON.stringify(malformed)+'\n');await assert.rejects(stream.drain(),/invalid attempt/);assert.equal(JSON.stringify(rows).includes('PRIVATE_SENTINEL'),false);
 }finally{await rm(dir,{recursive:true,force:true});}
});
test('terminal records keep stale reason and incomplete current attempt separate',async()=>{
 const dir=await mkdtemp(path.join(tmpdir(),'lasso-terminal-stream-'));
 try{
  const rows=[],stream=createAttemptStream(dir,'finalizer',row=>rows.push(row),()=>19),one='c'.repeat(32),two='d'.repeat(32);
  const terminal=ns=>({kind:'windows-tree-terminal',inspection:1,attempt:2,phase:'initial_tree_inspection',entered:true,currentReason:null,lastReason:'descendant_command_partial_copy',lastMatchesCurrent:false,spawned:true,exited:false,stdioClosed:false,resultCompleted:false,namespace:ns});
  await writeFile(path.join(dir,`${one}-terminal-1-2.json`),JSON.stringify(terminal(one))+'\n');await writeFile(path.join(dir,`${two}-terminal-1-2.json`),JSON.stringify(terminal(two))+'\n');await stream.drain();
  assert.equal(stream.terminalCount,2);assert.deepEqual(rows.map(x=>x.worker),[1,2]);assert.ok(rows.every(x=>x.lastMatchesCurrent===false&&x.currentReason===null&&x.resultCompleted===false));assert.ok(!JSON.stringify(rows).includes(one)&&!JSON.stringify(rows).includes(two));
  const bad={...terminal('e'.repeat(32)),resultCompleted:true};await writeFile(path.join(dir,`${bad.namespace}-terminal-1-2.json`),JSON.stringify(bad)+'\n');await assert.rejects(stream.drain(),/invalid terminal/);
 }finally{await rm(dir,{recursive:true,force:true});}
});
test('root-exit scope emits only its fixed caller label',async()=>{
 const dir=await mkdtemp(path.join(tmpdir(),'lasso-root-exit-stream-'));
 try{
  const ns='f'.repeat(32),rows=[],stream=createAttemptStream(dir,'root-exit',row=>rows.push(row),()=>1);
  const row={kind:'windows-tree-completed-partial',inspection:1,attempt:1,phase:'initial_tree_inspection',reason:'descendant_command_partial_copy',held:null,architecture:null,namespace:ns};
  await writeFile(path.join(dir,`${ns}-attempt-1-1.json`),JSON.stringify(row)+'\n');await stream.drain();
  assert.equal(rows.length,1);assert.equal(rows[0].fixture,'root-exit');assert.equal('namespace' in rows[0],false);
 }finally{await rm(dir,{recursive:true,force:true});}
});
