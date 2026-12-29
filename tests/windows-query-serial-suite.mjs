import assert from 'node:assert/strict';
import path from 'node:path';
import {execFileSync,spawn} from 'node:child_process';
import {mkdtemp,rm,mkdir,writeFile,readFile,readdir,copyFile} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {performance} from 'node:perf_hooks';
import {pathToFileURL} from 'node:url';
import {gateRestartFixture} from './windows-query-suite-transform.mjs';

const files=['tests/process-ownership.test.js','tests/lifecycle-actions.test.js','tests/lifecycle-start-concurrency.test.js','tests/start-serialization.test.js','tests/process-tree-exit-race.test.js','tests/managed-process-deadline.test.js','tests/windows-tree-inspection-diagnostics.test.js','tests/windows-tree-attempt-correlation.test.js','tests/windows-tree-control-snapshot.test.js','tests/windows-filtered-lifecycle.test.js','tests/windows-confirmed-exit.test.js','tests/real-admin-browser-rollback-fixture.test.js'];
const categories=new Set(['ok','command_size','command_query','command_bounds','command_empty','command_denied','command_length_changed','command_unsupported','command_native_failure','command_result_length','command_buffer_small','command_partial_copy','command_terminating','command_unsuccessful','command_buffer_overflow','other_failure']);

async function main(){
 if(process.platform!=='win32')throw new Error('Windows required');
 const owned=await mkdtemp(path.join(tmpdir(),'lasso-serial-query-'));
 const installed=path.resolve('dist/runtime/process/windows-process-inspector.exe'),suite=path.resolve('tests/process-ownership.test.js');
 const observations=path.join(owned,'observations');
 let originalHelper,originalSuite,primaryError,complete=false;
 try{
  originalHelper=await readFile(installed);originalSuite=await readFile(suite,'utf8');await mkdir(observations);
  const source=path.join(owned,'inspector.cs'),probe=path.join(owned,'inspector.exe');
  const native=await readFile(path.resolve('src/runtime/process/windows-process-inspector.cs'),'utf8'),marker='CommandLine = ReadCommandLine(processHandle)';
  assert.equal(native.split(marker).length,2,'expected one exact native query call');
  await writeFile(source,native.replace(marker,'CommandLine = ReadCommandLineForQualification(processHandle)'));
  const compiler=path.join(process.env.WINDIR,'Microsoft.NET/Framework64/v4.0.30319/csc.exe');
  try{execFileSync(compiler,['/nologo','/target:exe','/platform:anycpu','/optimize+','/main:ServiceLassoWindowsProcessInspector',`/out:${probe}`,source,path.resolve('tests/windows-command-query-probe.cs'),path.resolve('tests/windows-command-query-same-attempt.cs')],{timeout:15000,windowsHide:true});}catch{assert.fail('qualification compiler refused; no raw arguments or output emitted');}
  await copyFile(probe,installed);await writeFile(suite,gateRestartFixture(originalSuite));
  const env={...process.env,SERVICE_LASSO_QUALIFICATION_QUERY_DIR:observations,SERVICE_LASSO_QUALIFICATION_QUERY_SCOPE:'selected',SERVICE_LASSO_INSTANCE_REGISTRY_PATH:path.join(owned,'suite-instances.json')};delete env.NODE_TEST_CONTEXT;delete env.SERVICE_LASSO_QUALIFICATION_QUERY_ENABLED;
  const started=performance.now(),phases=[],summaries=[],filesSeen=new Map();let reporterBuffer='',invalid=false,timedOut=false,rootSeen=false;
  const child=spawn(process.execPath,['--test','--test-concurrency=1',`--test-reporter=${pathToFileURL(path.resolve('tests/windows-query-suite-reporter.mjs')).href}`,...files],{env,windowsHide:true,stdio:['ignore','pipe','ignore']});
  const stopForInvalid=()=>{invalid=true;child.kill();};
  child.stdout.setEncoding('utf8');
  child.stdout.on('data',chunk=>{
   reporterBuffer+=chunk;if(reporterBuffer.length>4096){stopForInvalid();return;}
   let split;while((split=reporterBuffer.indexOf('\n'))>=0){
    const line=reporterBuffer.slice(0,split);reporterBuffer=reporterBuffer.slice(split+1);let value;
    try{value=JSON.parse(line);}catch{stopForInvalid();return;}
    if(value?.kind==='windows-query-suite-phase'&&JSON.stringify(Object.keys(value).sort())===JSON.stringify(['kind','phase'])&&['selected_start','selected_pass','selected_fail'].includes(value.phase)){phases.push(value.phase);console.log(JSON.stringify({...value,elapsedMs:Math.round(performance.now()-started)}));}
    else if(value?.kind==='windows-query-suite-summary'&&JSON.stringify(Object.keys(value).sort())===JSON.stringify(['failed','kind','passed'])&&Number.isSafeInteger(value.passed)&&value.passed>=0&&Number.isSafeInteger(value.failed)&&value.failed>=0){summaries.push(value);console.log(JSON.stringify(value));}
    else{stopForInvalid();return;}
   }
  });
  async function drain(){
   for(const name of (await readdir(observations)).sort()){
    if(!/^[a-f0-9]{32}\.jsonl$/.test(name))throw new Error('invalid observation file name');
    let state=filesSeen.get(name);if(!state){state={invocation:filesSeen.size+1,lines:0};filesSeen.set(name,state);}
    const contents=await readFile(path.join(observations,name),'utf8');if(contents.length>1048576)throw new Error('observation file exceeded bound');
    const lines=contents.split('\n');lines.pop();if(lines.length<state.lines)throw new Error('observation file shortened');
    while(state.lines<lines.length){
     let row;try{row=JSON.parse(lines[state.lines]);}catch{throw new Error('invalid closed observation');}
     if(!row||typeof row!=='object'||Array.isArray(row)||JSON.stringify(Object.keys(row).sort())!==JSON.stringify(['architecture','heldHandleState','imageClass','query','subject'])||!['root','descendant'].includes(row.subject)||!['target_node','console_host','managed_launcher','other','unknown'].includes(row.imageClass)||!categories.has(row.query)||!['still_active_or_259','exit_query_failed','confirmed_exited','unknown'].includes(row.heldHandleState)||!['same','cross','unknown'].includes(row.architecture))throw new Error('invalid observation schema');
     state.lines++;if(row.subject==='root'&&row.query==='ok')rootSeen=true;
     console.log(JSON.stringify({kind:'windows-query-serial-row',invocation:state.invocation,ordinal:state.lines,elapsedMs:Math.round(performance.now()-started),row}));
    }
   }
  }
  let pending=Promise.resolve();
  const schedule=()=>{pending=pending.then(drain).catch(()=>{stopForInvalid();});};
  const interval=setInterval(schedule,250),timeout=setTimeout(()=>{timedOut=true;child.kill();},900000);
  const result=await new Promise(resolve=>{let settled=false;const finish=(code,signal,error)=>{if(!settled){settled=true;resolve({code,signal,error});}};child.once('error',error=>finish(null,null,error));child.once('close',(code,signal)=>finish(code,signal,null));});
  clearInterval(interval);clearTimeout(timeout);schedule();await pending;
  if(reporterBuffer.length!==0)invalid=true;
  const elapsedMs=Math.round(performance.now()-started);
  const outcome=invalid||timedOut||result.error||result.code===null||summaries.length!==1?'unobserved':result.code===0&&summaries[0].failed===0&&phases.includes('selected_start')&&phases.includes('selected_pass')&&rootSeen?'passed':'failed';
  console.log(JSON.stringify({kind:'windows-query-serial-result',qualificationOnly:true,phase:'serial_suite_process',outcome,elapsedMs,testProcessCompleted:result.code!==null&&!result.error&&!timedOut,rootObserved:rootSeen}));
  assert.equal(outcome,'passed','serial suite failed or was unobserved');complete=true;
 }catch(error){primaryError=error;throw error;}finally{
  const cleanupErrors=[];
  try{await rm(observations,{recursive:true,force:true});}catch(error){cleanupErrors.push(error);}
  try{if(originalSuite!==undefined)await writeFile(suite,originalSuite);}catch(error){cleanupErrors.push(error);}
  try{if(originalHelper!==undefined)await writeFile(installed,originalHelper);}catch(error){cleanupErrors.push(error);}
  if(complete&&cleanupErrors.length===0)await rm(owned,{recursive:true,force:true});
  if(cleanupErrors.length)throw new AggregateError([...(primaryError?[primaryError]:[]),...cleanupErrors],'serial suite diagnostic or cleanup failed');
 }
}
try{await main();}catch{console.error("serial suite diagnostic failed");process.exitCode=1;}
