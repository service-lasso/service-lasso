import test from 'node:test';
import assert from 'node:assert/strict';
import path from 'node:path';
import {execFileSync,spawnSync} from 'node:child_process';
import {mkdtemp,rm,mkdir,writeFile,readFile,readdir,copyFile} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {performance} from 'node:perf_hooks';
import {pathToFileURL} from 'node:url';
import {gateRestartFixture} from './windows-query-suite-transform.mjs';

const files=['tests/process-ownership.test.js','tests/lifecycle-actions.test.js','tests/lifecycle-start-concurrency.test.js','tests/start-serialization.test.js','tests/process-tree-exit-race.test.js','tests/managed-process-deadline.test.js','tests/windows-tree-inspection-diagnostics.test.js','tests/windows-tree-attempt-correlation.test.js','tests/windows-tree-control-snapshot.test.js','tests/windows-filtered-lifecycle.test.js','tests/windows-confirmed-exit.test.js','tests/real-admin-browser-rollback-fixture.test.js'];
const categories=new Set(['ok','command_size','command_query','command_bounds','command_empty','command_denied','command_length_changed','command_unsupported','command_native_failure','command_result_length','command_buffer_small','command_partial_copy','command_terminating','command_unsuccessful','command_buffer_overflow','other_failure']);

test('serial lifecycle suite observes only generated restart fixture queries',{skip:process.platform!=='win32'},async()=>{
 const owned=await mkdtemp(path.join(tmpdir(),'lasso-serial-query-'));
 const installed=path.resolve('dist/runtime/process/windows-process-inspector.exe'),suite=path.resolve('tests/process-ownership.test.js');
 const observations=path.join(owned,'observations'),gate=path.join(owned,'query-gate');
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
  const env={...process.env,SERVICE_LASSO_QUALIFICATION_QUERY_DIR:observations,SERVICE_LASSO_QUALIFICATION_QUERY_GATE:gate,SERVICE_LASSO_INSTANCE_REGISTRY_PATH:path.join(owned,'suite-instances.json')};delete env.NODE_TEST_CONTEXT;
  const started=performance.now();
  const result=spawnSync(process.execPath,['--test','--test-concurrency=1',`--test-reporter=${pathToFileURL(path.resolve('tests/windows-query-suite-reporter.mjs')).href}`,...files],{env,encoding:'utf8',windowsHide:true,stdio:['ignore','pipe','ignore'],maxBuffer:4096,timeout:900000});
  const elapsedMs=Math.round(performance.now()-started),records=[];
  for(const line of (typeof result.stdout==='string'?result.stdout:'').trim().split('\n').filter(Boolean)){
   let value;try{value=JSON.parse(line);}catch{assert.fail('invalid closed suite reporter record');}
   if(value?.kind==='windows-query-suite-phase')assert.ok(JSON.stringify(Object.keys(value).sort())===JSON.stringify(['kind','phase'])&&['selected_start','selected_pass','selected_fail'].includes(value.phase),'invalid suite phase');
   else assert.ok(value?.kind==='windows-query-suite-summary'&&JSON.stringify(Object.keys(value).sort())===JSON.stringify(['failed','kind','passed'])&&Number.isSafeInteger(value.passed)&&value.passed>=0&&Number.isSafeInteger(value.failed)&&value.failed>=0,'invalid suite summary');
   records.push(value);
  }
  const summary=records.filter(x=>x.kind==='windows-query-suite-summary');
  const phases=records.filter(x=>x.kind==='windows-query-suite-phase').map(x=>x.phase);
  const outcome=result.error||result.status===null||summary.length!==1?'unobserved':result.status===0&&summary[0].failed===0&&phases.includes('selected_pass')?'passed':'failed';
  const invocations=[];
  for(const name of await readdir(observations)){
   assert.ok(/^[a-f0-9]{32}\.jsonl$/.test(name),'invalid observation file name');
   const contents=await readFile(path.join(observations,name),'utf8');assert.ok(contents.endsWith('\n'),'incomplete observation');const rows=[];
   for(const line of contents.trimEnd().split('\n')){
    let row;try{row=JSON.parse(line);}catch{assert.fail('invalid closed observation');}
    assert.ok(row&&typeof row==='object'&&!Array.isArray(row)&&JSON.stringify(Object.keys(row).sort())===JSON.stringify(['architecture','heldHandleState','imageClass','query','subject']),'invalid observation schema');
    assert.ok(['root','descendant'].includes(row.subject));assert.ok(['target_node','console_host','managed_launcher','other','unknown'].includes(row.imageClass));assert.ok(categories.has(row.query));assert.ok(['still_active_or_259','exit_query_failed','confirmed_exited','unknown'].includes(row.heldHandleState));assert.ok(['same','cross','unknown'].includes(row.architecture));rows.push(row);
   }invocations.push(rows);
  }
  if(outcome==='passed')assert.ok(invocations.some(rows=>rows.some(row=>row.subject==='root'&&row.query==='ok')),'selected fixture requires an observed root query');
  console.log(JSON.stringify({kind:'windows-query-serial-suite',qualificationOnly:true,phase:'serial_suite_process',outcome,elapsedMs,testProcessCompleted:result.status!==null&&!result.error,phases,summary:summary[0]??null,invocations}));
  assert.equal(outcome,'passed','serial suite failed or was unobserved');complete=true;
 }catch(error){primaryError=error;throw error;}finally{
  const cleanupErrors=[];
  try{await rm(gate,{force:true});}catch(error){cleanupErrors.push(error);}
  try{await rm(observations,{recursive:true,force:true});}catch(error){cleanupErrors.push(error);}
  try{if(originalSuite!==undefined)await writeFile(suite,originalSuite);}catch(error){cleanupErrors.push(error);}
  try{if(originalHelper!==undefined)await writeFile(installed,originalHelper);}catch(error){cleanupErrors.push(error);}
  if(complete&&cleanupErrors.length===0)await rm(owned,{recursive:true,force:true});
  if(cleanupErrors.length)throw new AggregateError([...(primaryError?[primaryError]:[]),...cleanupErrors],'serial suite diagnostic or cleanup failed');
 }
});
