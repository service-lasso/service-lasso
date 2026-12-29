import path from 'node:path';
import {readdir,readFile} from 'node:fs/promises';
const categories=new Set(['ok','command_size','command_query','command_bounds','command_empty','command_denied','command_length_changed','command_unsupported','command_native_failure','command_result_length','command_buffer_small','command_partial_copy','command_terminating','command_unsuccessful','command_buffer_overflow','other_failure']);
export function createQueryStream(directory,emit,elapsed){
 const filesSeen=new Map();let rootSeen=false,rowCount=0;
 return {
  get rootSeen(){return rootSeen;},
  get rowCount(){return rowCount;},
  get incomplete(){return [...filesSeen.values()].some(state=>state.incomplete);},
  async drain(){
   for(const name of (await readdir(directory)).sort()){
    if(!/^[a-f0-9]{32}\.jsonl$/.test(name))throw new Error('invalid observation file name');
    let state=filesSeen.get(name);if(!state){state={invocation:filesSeen.size+1,lines:0,incomplete:false};filesSeen.set(name,state);}
    const contents=await readFile(path.join(directory,name),'utf8');if(contents.length>1048576)throw new Error('observation file exceeded bound');
    const lines=contents.split('\n');state.incomplete=lines.pop().length>0;if(lines.length<state.lines)throw new Error('observation file shortened');
    while(state.lines<lines.length){
     let row;try{row=JSON.parse(lines[state.lines]);}catch{throw new Error('invalid closed observation');}
     if(!row||typeof row!=='object'||Array.isArray(row)||JSON.stringify(Object.keys(row).sort())!==JSON.stringify(['architecture','heldHandleState','imageClass','query','subject'])||!['root','descendant'].includes(row.subject)||!['target_node','console_host','managed_launcher','other','unknown'].includes(row.imageClass)||!categories.has(row.query)||!['still_active_or_259','exit_query_failed','confirmed_exited','unknown'].includes(row.heldHandleState)||!['same','cross','unknown'].includes(row.architecture))throw new Error('invalid observation schema');
     state.lines++;rowCount++;if(row.subject==='root'&&row.query==='ok')rootSeen=true;
     emit({kind:'windows-query-serial-row',invocation:state.invocation,ordinal:state.lines,observationDeliveryElapsedMs:elapsed(),row});
    }
   }
  },
 };
}
