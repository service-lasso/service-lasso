import test from 'node:test';
import assert from 'node:assert/strict';
import path from 'node:path';
import {execFileSync,spawnSync} from 'node:child_process';
import {mkdtemp,rm,mkdir,writeFile,readFile,readdir,copyFile} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {performance} from 'node:perf_hooks';
import {pathToFileURL} from 'node:url';

const categories=new Set(['ok','command_size','command_query','command_bounds','command_empty','command_denied','command_length_changed','command_unsupported','command_native_failure','command_result_length','command_buffer_small','command_partial_copy','command_terminating','command_unsuccessful','command_buffer_overflow','other_failure']);
const callers=[
 {name:'dependency-provider',file:'tests/registry-runtime-state.test.js',title:'start does not restart dependencies that are already running'},
 {name:'bare-executable',file:'tests/process-ownership.test.js',title:'Windows managed launcher resolves a bare executable before starting an artifact-style ESM entrypoint'},
];

test('original Windows callers retain their assertions under same-attempt qualification observation',{skip:process.platform!=='win32'},async()=>{
 const owned=await mkdtemp(path.join(tmpdir(),'lasso-original-query-'));
 const installed=path.resolve('dist/runtime/process/windows-process-inspector.exe');
 let original,primaryError,complete=false;
 try{
  original=await readFile(installed);
  const source=path.join(owned,'inspector.cs'),probe=path.join(owned,'inspector.exe'),observations=path.join(owned,'observations');
  await mkdir(observations);
  // The outer node:test worker sets this variable; a nested CLI must be a fresh runner.
  for(const caller of callers){
   const fixture=path.join(owned,`${caller.name}-reporter-preflight.mjs`);
   await writeFile(fixture,`import test from 'node:test'; test(${JSON.stringify(caller.title)},()=>{});`);
   const env={...process.env,SERVICE_LASSO_QUALIFICATION_CALLER:caller.name};delete env.NODE_TEST_CONTEXT;
   const started=performance.now();
   const result=spawnSync(process.execPath,['--test',`--test-reporter=${pathToFileURL(path.resolve('tests/windows-original-caller-reporter.mjs')).href}`,`--test-name-pattern=^${caller.title}$`,fixture],{env,encoding:'utf8',windowsHide:true,stdio:['ignore','pipe','ignore'],maxBuffer:4096,timeout:180000});
   const expected=JSON.stringify({kind:'original-caller-outcome',caller:caller.name,outcome:'passed'});
   const passed=!result.error&&result.status===0&&result.stdout?.trim()===expected;
   console.log(JSON.stringify({kind:'windows-original-caller-preflight',caller:caller.name,phase:'reporter_preflight',outcome:passed?'passed':'unobserved',elapsedMs:Math.round(performance.now()-started)}));
   assert.ok(passed,'generated reporter preflight unobserved');
  }
  const native=await readFile(path.resolve('src/runtime/process/windows-process-inspector.cs'),'utf8'),marker='CommandLine = ReadCommandLine(processHandle)';
  assert.equal(native.split(marker).length,2,'expected one exact native query call');
  await writeFile(source,native.replace(marker,'CommandLine = ReadCommandLineForQualification(processHandle)'));
  const compiler=path.join(process.env.WINDIR,'Microsoft.NET/Framework64/v4.0.30319/csc.exe');
  try{execFileSync(compiler,['/nologo','/target:exe','/platform:anycpu','/optimize+','/main:ServiceLassoWindowsProcessInspector',`/out:${probe}`,source,path.resolve('tests/windows-command-query-probe.cs'),path.resolve('tests/windows-command-query-same-attempt.cs')],{timeout:15000,windowsHide:true});}catch{assert.fail('qualification compiler refused; no raw arguments or output emitted');}
  await copyFile(probe,installed);
  for(const caller of callers){
   for(let iteration=1;iteration<=6;iteration++){
    for(const name of await readdir(observations))await rm(path.join(observations,name),{force:true});
    const env={...process.env,SERVICE_LASSO_QUALIFICATION_QUERY_DIR:observations,SERVICE_LASSO_QUALIFICATION_CALLER:caller.name,SERVICE_LASSO_INSTANCE_REGISTRY_PATH:path.join(owned,`${caller.name}-${iteration}-instances.json`)};delete env.NODE_TEST_CONTEXT;
    const started=performance.now();
    const result=spawnSync(process.execPath,['--test',`--test-reporter=${pathToFileURL(path.resolve('tests/windows-original-caller-reporter.mjs')).href}`,`--test-name-pattern=^${caller.title}$`,caller.file],{env,encoding:'utf8',windowsHide:true,stdio:['ignore','pipe','ignore'],maxBuffer:4096,timeout:180000});
    const elapsedMs=Math.round(performance.now()-started);
    const output=typeof result.stdout==='string'?result.stdout.trim():'';
    const passRecord=JSON.stringify({kind:'original-caller-outcome',caller:caller.name,outcome:'passed'});
    const failRecord=JSON.stringify({kind:'original-caller-outcome',caller:caller.name,outcome:'failed'});
    const outcome=result.error||result.status===null?'unobserved':result.status===0&&output===passRecord?'passed':result.status!==0&&output===failRecord?'failed':'unobserved';
    const invocations=[];
    for(const name of await readdir(observations)){
     assert.ok(/^[a-f0-9]{32}\.jsonl$/.test(name),'invalid observation file name');
     const contents=await readFile(path.join(observations,name),'utf8');assert.ok(contents.endsWith('\n'),'incomplete observation');
     const rows=[];for(const line of contents.trimEnd().split('\n')){
      let row;try{row=JSON.parse(line);}catch{assert.fail('invalid closed observation');}
      assert.ok(row&&typeof row==='object'&&!Array.isArray(row)&&JSON.stringify(Object.keys(row).sort())===JSON.stringify(['architecture','heldHandleState','imageClass','query','subject']),'invalid observation schema');
      assert.ok(['root','descendant'].includes(row.subject));assert.ok(['target_node','console_host','managed_launcher','other','unknown'].includes(row.imageClass));assert.ok(categories.has(row.query));assert.ok(['still_active_or_259','exit_query_failed','confirmed_exited','unknown'].includes(row.heldHandleState));assert.ok(['same','cross','unknown'].includes(row.architecture));rows.push(row);
     }invocations.push(rows);
    }
    if(outcome==='passed')assert.ok(invocations.some(rows=>rows.some(row=>row.subject==='root'&&row.query==='ok')),'original caller requires an observed root query');
    console.log(JSON.stringify({kind:'windows-original-caller-query',caller:caller.name,iteration,qualificationOnly:true,phase:'original_test_process',outcome,elapsedMs,testProcessCompleted:result.status!==null&&!result.error,invocations}));
    assert.equal(outcome,'passed','original caller failed or outcome was unobserved');
   }
  }
  complete=true;
 }catch(error){primaryError=error;throw error;}finally{
  const cleanupErrors=[];
  try{await rm(path.join(owned,'observations'),{recursive:true,force:true});}catch(error){cleanupErrors.push(error);}
  try{if(original!==undefined)await writeFile(installed,original);}catch(error){cleanupErrors.push(error);}
  if(complete&&cleanupErrors.length===0)await rm(owned,{recursive:true,force:true});
  if(cleanupErrors.length)throw new AggregateError([...(primaryError?[primaryError]:[]),...cleanupErrors],'original caller diagnostic or cleanup failed');
 }
});
