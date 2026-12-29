import path from 'node:path';
import {readdir,readFile} from 'node:fs/promises';
const reasons=new Set(['root_command_partial_copy','descendant_command_partial_copy']);
const phases=new Set(['initial_tree_inspection','stabilized_tree_inspection']);
const ordinal=value=>Number.isInteger(value)&&value>=1&&value<=1000;
export function createAttemptStream(directory,fixture,emit,elapsed){
 if(!['health','finalizer','root-exit'].includes(fixture))throw new Error('invalid fixture');
 const seen=new Set(),workers=new Map();let incomplete=false,attemptCount=0,terminalCount=0;
 return {
  get incomplete(){return incomplete;},get attemptCount(){return attemptCount;},get terminalCount(){return terminalCount;},
  async drain(){
   incomplete=false;const names=(await readdir(directory)).sort();if(names.length>1000)throw new Error('too many records');
   for(const name of names){
    if(seen.has(name))continue;
    const match=/^([a-f0-9]{32})-(attempt|terminal)-([1-9][0-9]{0,3})-([1-9][0-9]{0,3})\.json$/.exec(name);if(!match)throw new Error('invalid record name');
    const raw=await readFile(path.join(directory,name),'utf8');if(raw.length>2048)throw new Error('record too large');if(!raw.endsWith('\n')){incomplete=true;continue;}
    let row;try{row=JSON.parse(raw);}catch{throw new Error('invalid record');}
    if(!row||typeof row!=='object'||Array.isArray(row)||JSON.stringify(row)+'\n'!==raw||row.namespace!==match[1]||row.inspection!==Number(match[3])||row.attempt!==Number(match[4])||!ordinal(row.inspection)||!ordinal(row.attempt)||!phases.has(row.phase))throw new Error('invalid record schema');
    if(match[2]==='attempt'){
     if(row.kind!=='windows-tree-completed-partial'||JSON.stringify(Object.keys(row).sort())!==JSON.stringify(['architecture','attempt','held','inspection','kind','namespace','phase','reason'])||!reasons.has(row.reason)||!((row.held===null&&row.architecture===null)||(['still_active_or_259','exit_query_failed'].includes(row.held)&&['same','cross','unknown'].includes(row.architecture))))throw new Error('invalid attempt');
     attemptCount++;
    }else{
     if(row.kind!=='windows-tree-terminal'||JSON.stringify(Object.keys(row).sort())!==JSON.stringify(['attempt','currentReason','entered','exited','inspection','kind','lastMatchesCurrent','lastReason','namespace','phase','resultCompleted','spawned','stdioClosed'])||!(row.currentReason===null||reasons.has(row.currentReason))||!(row.lastReason===null||reasons.has(row.lastReason))||![row.entered,row.lastMatchesCurrent,row.spawned,row.exited,row.stdioClosed,row.resultCompleted].every(x=>typeof x==='boolean')||row.resultCompleted&&!row.stdioClosed||row.stdioClosed&&!row.exited||row.exited&&!row.spawned||!row.entered&&(row.spawned||row.exited||row.stdioClosed||row.resultCompleted||row.lastMatchesCurrent)||row.lastMatchesCurrent&&row.lastReason===null)throw new Error('invalid terminal');
     terminalCount++;
    }
    if(!workers.has(row.namespace)){if(workers.size>=128)throw new Error('too many workers');workers.set(row.namespace,workers.size+1);}
    const {namespace,...closed}=row;seen.add(name);emit({...closed,fixture,worker:workers.get(namespace),observationDeliveryElapsedMs:elapsed()});
   }
  },
 };
}
