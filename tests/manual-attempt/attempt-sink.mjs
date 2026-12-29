// Manual test-only sink: bounded failure-only fields, never awaited by the runtime.
import {writeFile} from 'node:fs/promises';
import path from 'node:path';
import {randomBytes} from 'node:crypto';
let nextInspection=0,pending=0,namespace=null;const writes=new Set();
const phases=new Set(['initial_tree_inspection','stabilized_tree_inspection']);
const reasons=new Set(['root_command_partial_copy','descendant_command_partial_copy']);
const ordinal=value=>Number.isInteger(value)&&value>=1&&value<=1000;
function enabled(){return process.env.SERVICE_LASSO_QUALIFICATION_QUERY_SCOPE==='selected'&&process.env.SERVICE_LASSO_QUALIFICATION_QUERY_ENABLED==='1';}
export function openInspection(phase){
 try{if(!enabled()||!phases.has(phase)||nextInspection>=1000)return null;return ++nextInspection;}catch{return null;}
}
function emit(row){
 try{
  if(!enabled()||pending>=64)return;
  const directory=process.env.SERVICE_LASSO_QUALIFICATION_ATTEMPT_DIR;if(!directory)return;
  if(namespace===null)namespace=randomBytes(16).toString('hex');
  row={...row,namespace};
  const file=`${namespace}-${row.kind==='windows-tree-completed-partial'?'attempt':'terminal'}-${row.inspection}-${row.attempt}.json`;
  pending++;
  const write=writeFile(path.join(directory,file),JSON.stringify(row)+'\n',{flag:'wx'}).catch(()=>{}).finally(()=>{pending--;writes.delete(write);});
  writes.add(write);
 }catch{/* Observational failures never alter inspection. */}
}
export function observeAttempt(id,phase,attempt,reason,receipt){
 try{
  if(!ordinal(id)||!ordinal(attempt)||!phases.has(phase)||!reasons.has(reason))return;
  let held=null,architecture=null;
  if(receipt&&typeof receipt==='object'&&['still_active_or_259','exit_query_failed'].includes(receipt.heldHandleState)&&['same','cross','unknown'].includes(receipt.architectureRelation)){held=receipt.heldHandleState;architecture=receipt.architectureRelation;}
  emit({kind:'windows-tree-completed-partial',inspection:id,attempt,phase,reason,held,architecture});
 }catch{}
}
export function observeTerminal(id,phase,attempt,entered,currentReason,lastReason,lastMatchesCurrent,progress){
 try{
  if(!ordinal(id)||!ordinal(attempt)||!phases.has(phase)||!(reasons.has(currentReason)||reasons.has(lastReason)))return;
  const current=reasons.has(currentReason)?currentReason:null,last=reasons.has(lastReason)?lastReason:null;
  const p=progress&&typeof progress==='object'?progress:null;
  emit({kind:'windows-tree-terminal',inspection:id,attempt,phase,entered:entered===true,currentReason:current,lastReason:last,lastMatchesCurrent:lastMatchesCurrent===true,spawned:p?.spawnedAt!=null,exited:p?.exitedAt!=null,stdioClosed:p?.stdioClosedAt!=null,resultCompleted:p?.resultCompletedAt!=null});
 }catch{}
}
// Used only by local controls, never called by the runtime observer.
export async function flushControlledWrites(){await Promise.all([...writes]);}
