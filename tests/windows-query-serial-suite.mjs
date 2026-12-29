import assert from 'node:assert/strict';
import path from 'node:path';
import {execFileSync,spawn} from 'node:child_process';
import {watch} from 'node:fs';
import {createHash} from 'node:crypto';
import {mkdtemp,mkdir,writeFile,readFile,copyFile} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {performance} from 'node:perf_hooks';
import {pathToFileURL} from 'node:url';
import {fixtures,gateFixture} from './windows-query-suite-transform.mjs';
import {createQueryStream} from './windows-query-stream.mjs';
import {suiteOutcome} from './windows-query-suite-outcome.mjs';
import {instrumentFailureOnly} from './windows-query-native-transform.mjs';

const files=['tests/process-ownership.test.js','tests/lifecycle-actions.test.js','tests/lifecycle-start-concurrency.test.js','tests/start-serialization.test.js','tests/process-tree-exit-race.test.js','tests/managed-process-deadline.test.js','tests/windows-tree-inspection-diagnostics.test.js','tests/windows-tree-attempt-correlation.test.js','tests/windows-tree-control-snapshot.test.js','tests/windows-filtered-lifecycle.test.js','tests/windows-confirmed-exit.test.js','tests/real-admin-browser-rollback-fixture.test.js'];


async function main(){
 if(process.platform!=='win32'||process.env.GITHUB_ACTIONS!=='true')throw new Error('Dedicated hosted Windows runner required');
 const fixture=process.env.SERVICE_LASSO_QUALIFICATION_SUITE;if(!fixtures[fixture])throw new Error('Unknown fixture');
 const owned=await mkdtemp(path.join(tmpdir(),'lasso-serial-query-'));
 const installed=path.resolve('dist/runtime/process/windows-process-inspector.exe'),suite=path.resolve(fixtures[fixture].file);
 const observations=path.join(owned,'observations');
 let originalSuite;
 try{
  originalSuite=await readFile(suite,'utf8');await mkdir(observations);
  const source=path.join(owned,'inspector.cs'),probe=path.join(owned,'inspector.exe');
  const native=await readFile(path.resolve('src/runtime/process/windows-process-inspector.cs'),'utf8');
  await writeFile(source,instrumentFailureOnly(native));
  const compiler=path.join(process.env.WINDIR,'Microsoft.NET/Framework64/v4.0.30319/csc.exe');
  try{execFileSync(compiler,['/nologo','/target:exe','/platform:anycpu','/optimize+','/main:ServiceLassoWindowsProcessInspector',`/out:${probe}`,source,path.resolve('tests/windows-command-query-probe.cs'),path.resolve('tests/windows-command-query-failure-only.cs')],{timeout:15000,windowsHide:true});}catch{assert.fail('qualification compiler refused; no raw arguments or output emitted');}
  const helperBytes=await readFile(probe),helperSha256=createHash('sha256').update(helperBytes).digest('hex');
  const preflight=path.join(owned,'controlled-preflight');await mkdir(preflight);
  const preflightEnv={...process.env,SERVICE_LASSO_QUALIFICATION_QUERY_SCOPE:'selected',SERVICE_LASSO_QUALIFICATION_QUERY_ENABLED:'1',SERVICE_LASSO_QUALIFICATION_QUERY_DIR:preflight};
  try{execFileSync(probe,['--qualification-selftest'],{env:preflightEnv,stdio:'ignore',timeout:15000,windowsHide:true});}catch{assert.fail('controlled failure observer preflight failed');}
  const controlled=[];const preflightStream=createQueryStream(preflight,value=>controlled.push(value),()=>0);await preflightStream.drain();
  assert.ok(!preflightStream.incomplete&&controlled.length===1&&controlled[0].row.subject==='descendant'&&controlled[0].row.query==='command_partial_copy'&&controlled[0].row.heldHandleState==='still_active_or_259'&&controlled[0].row.architecture==='same','invalid controlled observer result');
  console.log(JSON.stringify({kind:'windows-query-failure-preflight',fixture,outcome:'passed',control:'direct_injected_code_on_self_handle',successfulQueryWrites:0,helperSha256}));
  await copyFile(probe,installed);assert.ok((await readFile(installed)).equals(helperBytes),'qualification helper changed');await writeFile(suite,gateFixture(originalSuite,fixture));
  const env={...process.env,SERVICE_LASSO_QUALIFICATION_QUERY_DIR:observations,SERVICE_LASSO_QUALIFICATION_QUERY_SCOPE:'selected',SERVICE_LASSO_INSTANCE_REGISTRY_PATH:path.join(owned,'suite-instances.json')};delete env.NODE_TEST_CONTEXT;delete env.SERVICE_LASSO_QUALIFICATION_QUERY_ENABLED;
  const started=performance.now(),phases=[],summaries=[];let reporterBuffer='',invalid=false;
  const queryStream=createQueryStream(observations,value=>{if(value.row.query!=='command_partial_copy')throw new Error('unexpected query category');console.log(JSON.stringify({...value,fixture}));},()=>Math.round(performance.now()-started));
  const selectedFiles=fixture==='health'?files:['tests/process-ownership.test.js','tests/registry-runtime-state.test.js'];
  const suiteArgs=fixture==='health'?[]:['--test-force-exit'];
  const watcher=watch(observations);
  const child=spawn(process.execPath,['--test','--test-concurrency=1',...suiteArgs,`--test-reporter=${pathToFileURL(path.resolve('tests/windows-query-suite-reporter.mjs')).href}`,...selectedFiles],{env,windowsHide:true,stdio:['ignore','pipe','ignore']});
  const stopForInvalid=()=>{invalid=true;reporterBuffer='';};
  child.stdout.setEncoding('utf8');
  child.stdout.on('data',chunk=>{
   if(invalid)return;
   reporterBuffer+=chunk;if(reporterBuffer.length>4096){stopForInvalid();return;}
   let split;while((split=reporterBuffer.indexOf('\n'))>=0){
    const line=reporterBuffer.slice(0,split);reporterBuffer=reporterBuffer.slice(split+1);let value;
    try{value=JSON.parse(line);}catch{stopForInvalid();return;}
    if(value?.kind==='windows-query-suite-phase'&&JSON.stringify(Object.keys(value).sort())===JSON.stringify(['fixture','kind','phase'])&&value.fixture===fixture&&['selected_start','selected_pass','selected_fail','selected_skip'].includes(value.phase)){phases.push(value.phase);console.log(JSON.stringify({...value,reporterDeliveryElapsedMs:Math.round(performance.now()-started)}));}
    else if(value?.kind==='windows-query-suite-summary'&&JSON.stringify(Object.keys(value).sort())===JSON.stringify(['failed','fixture','kind','passed','skipped'])&&value.fixture===fixture&&Number.isSafeInteger(value.passed)&&value.passed>=0&&Number.isSafeInteger(value.failed)&&value.failed>=0&&Number.isSafeInteger(value.skipped)&&value.skipped>=0){summaries.push(value);console.log(JSON.stringify(value));}
    else{stopForInvalid();return;}
   }
  });
  let pending=Promise.resolve();
  const schedule=()=>{if(!invalid)pending=pending.then(()=>invalid?undefined:queryStream.drain()).catch(()=>{stopForInvalid();});};
  let delay;watcher.on('change',()=>{if(!invalid){clearTimeout(delay);delay=setTimeout(schedule,100);}});watcher.on('error',()=>{stopForInvalid();});
  const result=await new Promise(resolve=>{let settled=false;const finish=(code,signal,error)=>{if(!settled){settled=true;resolve({code,signal,error});}};child.once('error',error=>finish(null,null,error));child.once('close',(code,signal)=>finish(code,signal,null));});
  watcher.close();clearTimeout(delay);schedule();await pending;
  if(reporterBuffer.length!==0)invalid=true;
  const elapsedMs=Math.round(performance.now()-started);
  const outcome=suiteOutcome({invalid,incomplete:queryStream.incomplete,code:result.code,error:result.error,summaries,phases,rootSeen:queryStream.rootSeen,requireRoot:false});
  const failureObservation=invalid||queryStream.incomplete?'unobserved':queryStream.rowCount?'captured_partial_copy':'not_observed';
  console.log(JSON.stringify({kind:'windows-query-serial-result',fixture,qualificationOnly:true,phase:'serial_suite_process',outcome,elapsedMs,testProcessCompleted:result.code!==null&&!result.error,failureObservation}));
  assert.equal(outcome,'passed','serial suite failed or was unobserved');
  assert.equal(failureObservation,'not_observed','partial-copy observed or observation incomplete');
 }finally{
  console.log(JSON.stringify({kind:'windows-query-disposition',disposition:'retained_until_hosted_runner_teardown',descendantDrain:'unproved'}));
 }
}
try{await main();}catch{console.error("serial suite diagnostic failed");process.exitCode=1;}
