import assert from 'node:assert/strict';
import path from 'node:path';
import {execFileSync,spawn} from 'node:child_process';
import {mkdtemp,rm,mkdir,writeFile,readFile,copyFile} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {performance} from 'node:perf_hooks';
import {pathToFileURL} from 'node:url';
import {fixtures,gateFixture} from './windows-query-suite-transform.mjs';
import {createQueryStream} from './windows-query-stream.mjs';

const files=['tests/process-ownership.test.js','tests/lifecycle-actions.test.js','tests/lifecycle-start-concurrency.test.js','tests/start-serialization.test.js','tests/process-tree-exit-race.test.js','tests/managed-process-deadline.test.js','tests/windows-tree-inspection-diagnostics.test.js','tests/windows-tree-attempt-correlation.test.js','tests/windows-tree-control-snapshot.test.js','tests/windows-filtered-lifecycle.test.js','tests/windows-confirmed-exit.test.js','tests/real-admin-browser-rollback-fixture.test.js'];


async function main(){
 if(process.platform!=='win32')throw new Error('Windows required');
 const fixture=process.env.SERVICE_LASSO_QUALIFICATION_SUITE;if(!fixtures[fixture])throw new Error('Unknown fixture');
 const owned=await mkdtemp(path.join(tmpdir(),'lasso-serial-query-'));
 const installed=path.resolve('dist/runtime/process/windows-process-inspector.exe'),suite=path.resolve(fixtures[fixture].file);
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
  await copyFile(probe,installed);await writeFile(suite,gateFixture(originalSuite,fixture));
  const env={...process.env,SERVICE_LASSO_QUALIFICATION_QUERY_DIR:observations,SERVICE_LASSO_QUALIFICATION_QUERY_SCOPE:'selected',SERVICE_LASSO_INSTANCE_REGISTRY_PATH:path.join(owned,'suite-instances.json')};delete env.NODE_TEST_CONTEXT;delete env.SERVICE_LASSO_QUALIFICATION_QUERY_ENABLED;
  const started=performance.now(),phases=[],summaries=[];let reporterBuffer='',invalid=false,timedOut=false;
  const queryStream=createQueryStream(observations,value=>console.log(JSON.stringify({...value,fixture})),()=>Math.round(performance.now()-started));
  const selectedFiles=fixture==='health'?files:['tests/process-ownership.test.js','tests/registry-runtime-state.test.js'];
  const suiteArgs=fixture==='health'?[]:['--test-force-exit'];
  const child=spawn(process.execPath,['--test','--test-concurrency=1',...suiteArgs,`--test-reporter=${pathToFileURL(path.resolve('tests/windows-query-suite-reporter.mjs')).href}`,...selectedFiles],{env,windowsHide:true,stdio:['ignore','pipe','ignore']});
  const stopForInvalid=()=>{invalid=true;child.kill();};
  child.stdout.setEncoding('utf8');
  child.stdout.on('data',chunk=>{
   reporterBuffer+=chunk;if(reporterBuffer.length>4096){stopForInvalid();return;}
   let split;while((split=reporterBuffer.indexOf('\n'))>=0){
    const line=reporterBuffer.slice(0,split);reporterBuffer=reporterBuffer.slice(split+1);let value;
    try{value=JSON.parse(line);}catch{stopForInvalid();return;}
    if(value?.kind==='windows-query-suite-phase'&&JSON.stringify(Object.keys(value).sort())===JSON.stringify(['fixture','kind','phase'])&&value.fixture===fixture&&['selected_start','selected_pass','selected_fail'].includes(value.phase)){phases.push(value.phase);console.log(JSON.stringify({...value,reporterDeliveryElapsedMs:Math.round(performance.now()-started)}));}
    else if(value?.kind==='windows-query-suite-summary'&&JSON.stringify(Object.keys(value).sort())===JSON.stringify(['failed','fixture','kind','passed'])&&value.fixture===fixture&&Number.isSafeInteger(value.passed)&&value.passed>=0&&Number.isSafeInteger(value.failed)&&value.failed>=0){summaries.push(value);console.log(JSON.stringify(value));}
    else{stopForInvalid();return;}
   }
  });
  let pending=Promise.resolve();
  const schedule=()=>{pending=pending.then(()=>queryStream.drain()).catch(()=>{stopForInvalid();});};
  const interval=setInterval(schedule,250),timeout=setTimeout(()=>{timedOut=true;child.kill();},900000);
  const result=await new Promise(resolve=>{let settled=false;const finish=(code,signal,error)=>{if(!settled){settled=true;resolve({code,signal,error});}};child.once('error',error=>finish(null,null,error));child.once('close',(code,signal)=>finish(code,signal,null));});
  clearInterval(interval);clearTimeout(timeout);schedule();await pending;
  if(reporterBuffer.length!==0)invalid=true;
  const elapsedMs=Math.round(performance.now()-started);
  const outcome=invalid||queryStream.incomplete||timedOut||result.error||result.code===null||summaries.length!==1?'unobserved':result.code===0&&summaries[0].failed===0&&phases.includes('selected_start')&&phases.includes('selected_pass')&&queryStream.rootSeen?'passed':'failed';
  console.log(JSON.stringify({kind:'windows-query-serial-result',fixture,qualificationOnly:true,phase:'serial_suite_process',outcome,elapsedMs,testProcessCompleted:result.code!==null&&!result.error&&!timedOut,rootObserved:queryStream.rootSeen}));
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
