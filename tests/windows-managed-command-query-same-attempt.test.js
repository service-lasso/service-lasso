import test from 'node:test';
import assert from 'node:assert/strict';
import path from 'node:path';
import {execFileSync} from 'node:child_process';
import {mkdtemp,rm,mkdir,writeFile,readFile,readdir,copyFile} from 'node:fs/promises';
import {startApiServer} from '../dist/server/index.js';
import {getLifecycleState,resetLifecycleState} from '../dist/runtime/lifecycle/store.js';
import {tmpdir} from 'node:os';
import {discoverServices} from '../dist/runtime/discovery/discoverServices.js';
import {createDirectExecutionPlan} from '../dist/runtime/providers/direct.js';
import {startManagedProcess,stopAllManagedProcesses,setManagedProcessEnrollmentHookForTests} from '../dist/runtime/execution/supervisor.js';
import {lifecycleFailureDiagnostic} from './lifecycle-failure-diagnostics.js';
import {makeTempServicesRoot,writeExecutableFixtureService} from './test-helpers.js';
const categories=new Set(['ok','not_opened','identity_unavailable','command_size','command_query','command_bounds','command_empty','command_denied','command_length_changed','command_unsupported','command_native_failure','command_result_length','command_buffer_small','command_partial_copy','command_terminating','command_unsuccessful','command_buffer_overflow','other_failure']);
test('actual Windows managed startup records same-attempt command queries', {skip:process.platform!=='win32'},async()=>{
 const owned=await mkdtemp(path.join(tmpdir(),'lasso-command-query-native-'));const old=process.env.SERVICE_LASSO_ENABLE_TEST_HOOKS,oldDir=process.env.SERVICE_LASSO_QUALIFICATION_QUERY_DIR;let confirmed=false,outerPrimaryError,original; const installed=path.resolve('dist/runtime/process/windows-process-inspector.exe');
 try{
  original=await readFile(installed);process.env.SERVICE_LASSO_ENABLE_TEST_HOOKS='1';
  const compiler=path.join(process.env.WINDIR,'Microsoft.NET/Framework64/v4.0.30319/csc.exe'),probe=path.join(owned,'inspector.exe'),source=path.join(owned,'inspector.cs'),observationsDir=path.join(owned,'observations');
  await mkdir(observationsDir); delete process.env.SERVICE_LASSO_QUALIFICATION_QUERY_DIR;
  const native=await readFile(path.resolve('src/runtime/process/windows-process-inspector.cs'),'utf8');
  const marker='CommandLine = ReadCommandLine(processHandle)'; assert.equal(native.split(marker).length,2,'expected one exact native query call');
  await writeFile(source,native.replace(marker,'CommandLine = ReadCommandLineForQualification(processHandle)'));
  try{execFileSync(compiler,['/nologo','/target:exe','/platform:anycpu','/optimize+','/main:ServiceLassoWindowsProcessInspector',`/out:${probe}`,source,path.resolve('tests/windows-command-query-probe.cs'),path.resolve('tests/windows-command-query-same-attempt.cs')],{timeout:15000,windowsHide:true});}catch{assert.fail('qualification compiler refused; no raw arguments or output emitted');}
  await copyFile(probe,installed);
  for(let iteration=1;iteration<=30;iteration++){
   const bareCaller=iteration>24,apiCaller=iteration>12&&!bareCaller,generationCaller=iteration>18&&!bareCaller,serviceId=bareCaller?'launch-bare-artifact-esm-service':generationCaller?'provider-service':'command-query-service';
   const {tempRoot,servicesRoot,workspaceRoot}=await makeTempServicesRoot('service-lasso-command-query-start-');let clean=false,apiServer,primaryError;
   try{
    if(apiCaller||bareCaller)resetLifecycleState();
    const {serviceRoot}=await writeExecutableFixtureService(servicesRoot,serviceId,generationCaller?{captureEnvKeys:['SERVICE_ID'],captureEnvFileRelativePath:'./runtime/provider-env.json'}:{});
    let markerPath,handle;if(bareCaller){const scriptPath=path.join(serviceRoot,'runtime','server.js');markerPath=path.join(serviceRoot,'runtime','bare-artifact-esm.marker');await writeFile(scriptPath,`import { writeFile } from \"node:fs/promises\";\nawait writeFile(${JSON.stringify(markerPath)}, JSON.stringify({ pid: process.pid }), \"utf8\");\nsetInterval(() => {}, 1000);`);const manifestPath=path.join(serviceRoot,'service.json'),manifest=JSON.parse(await readFile(manifestPath,'utf8'));manifest.executable=path.basename(process.execPath,path.extname(process.execPath));manifest.args=[path.relative(serviceRoot,scriptPath)];await writeFile(manifestPath,JSON.stringify(manifest,null,2));}
    if(apiCaller){if(!generationCaller){const stateRoot=path.join(serviceRoot,'.state');await mkdir(stateRoot,{recursive:true});await writeFile(path.join(stateRoot,'install.json'),JSON.stringify({installed:true}),'utf8');await writeFile(path.join(stateRoot,'config.json'),JSON.stringify({configured:true}),'utf8');}apiServer=await startApiServer({port:0,servicesRoot,workspaceRoot});if(generationCaller){for(const action of ['install','config']){const response=await fetch(`${apiServer.url}/api/services/${serviceId}/${action}`,{method:'POST',headers:{'content-type':'application/json'},body:JSON.stringify({confirm:true})});await response.json();assert.equal(response.status,200,`provider ${action} failed`);}}}const [service]=await discoverServices(servicesRoot);
    for(const name of await readdir(observationsDir)) await rm(path.join(observationsDir,name));
    process.env.SERVICE_LASSO_QUALIFICATION_QUERY_DIR=observationsDir;
    let failed=false;
    try{
     if(apiCaller){const response=await fetch(`${apiServer.url}/api/services/${serviceId}/start`,{method:'POST',headers:{'content-type':'application/json'},body:JSON.stringify({confirm:true})});await response.json();failed=response.status!==200;if(failed)console.error(lifecycleFailureDiagnostic({httpStatus:response.status,state:getLifecycleState(serviceId)}));}
     else handle=await startManagedProcess({service,executionPlan:createDirectExecutionPlan(service.manifest),workspaceRoot});
    }catch(error){failed=true;console.error(lifecycleFailureDiagnostic({error}));}
    delete process.env.SERVICE_LASSO_QUALIFICATION_QUERY_DIR;
    const invocations=[];for(const name of await readdir(observationsDir)){assert.ok(/^[a-f0-9]{32}\.jsonl$/.test(name),'invalid observation file name');const contents=await readFile(path.join(observationsDir,name),'utf8');assert.ok(contents.endsWith('\n'));const rows=[];for(const line of contents.trimEnd().split('\n')){let row;try{row=JSON.parse(line);}catch{assert.fail('invalid closed observation');}assert.ok(JSON.stringify(Object.keys(row).sort())===JSON.stringify(['architecture','heldHandleState','imageClass','query','subject']),'invalid observation schema');assert.ok(['root','descendant'].includes(row.subject));assert.ok(['target_node','console_host','managed_launcher','other','unknown'].includes(row.imageClass));assert.ok(categories.has(row.query));assert.ok(['still_active_or_259','exit_query_failed','confirmed_exited','unknown'].includes(row.heldHandleState));assert.ok(['same','cross','unknown'].includes(row.architecture));rows.push(row);}invocations.push(rows);}
    if(!failed)assert.ok(invocations.some(rows=>rows.some(row=>row.subject==='root'&&row.query==='ok')),'successful startup requires at least one actual successful root query');
    console.log(JSON.stringify({kind:'windows-command-query-same-attempt',iteration,caller:bareCaller?'bare-executable-start':generationCaller?'dependency-provider-start':apiCaller?'api-initial-start':'direct-managed-start',qualificationOnly:true,managedStartSucceeded:!failed,invocations}));
    // A separate native observation never grants admission or hides a real failure.
    assert.equal(failed,false,'actual managed startup refused; closed native observation retained');
    if(bareCaller){let marker;const deadline=Date.now()+5000;while(Date.now()<deadline){try{marker=JSON.parse(await readFile(markerPath,'utf8'));break;}catch(error){if(error?.code!=='ENOENT')assert.fail('bare fixture marker could not be read');await new Promise(resolve=>setTimeout(resolve,25));}}assert.ok(marker&&Number.isInteger(marker.pid)&&marker.pid>0,'bare fixture marker unavailable');assert.ok(marker.pid!==handle.pid,'bare fixture target must differ from launcher');}
    await apiServer?.stop();apiServer=undefined;await stopAllManagedProcesses();clean=true;
   }catch(error){primaryError=error;throw error;}finally{
    setManagedProcessEnrollmentHookForTests(null);const cleanupErrors=[];
    try{await apiServer?.stop();}catch(error){cleanupErrors.push(error);}
    try{await stopAllManagedProcesses();}catch(error){cleanupErrors.push(error);}
    if(apiCaller||bareCaller)resetLifecycleState();
    if(clean&&cleanupErrors.length===0)await rm(tempRoot,{recursive:true,force:true});
    if(cleanupErrors.length)throw new AggregateError([...(primaryError?[primaryError]:[]),...cleanupErrors],'Windows query cohort or owned cleanup failed');
   }
  }
  confirmed=true;
 }catch(error){outerPrimaryError=error;throw error;}finally{
  const cleanupErrors=[];
  try{
   try{setManagedProcessEnrollmentHookForTests(null);}catch(error){cleanupErrors.push(error);}
   try{await stopAllManagedProcesses();}catch(error){cleanupErrors.push(error);}
  }finally{try{await rm(path.join(owned,'observations'),{recursive:true,force:true});}catch(error){cleanupErrors.push(error);}try{if(original!==undefined)await writeFile(installed,original);}catch(error){cleanupErrors.push(error);}finally{if(oldDir===undefined)delete process.env.SERVICE_LASSO_QUALIFICATION_QUERY_DIR;else process.env.SERVICE_LASSO_QUALIFICATION_QUERY_DIR=oldDir;if(old===undefined)delete process.env.SERVICE_LASSO_ENABLE_TEST_HOOKS;else process.env.SERVICE_LASSO_ENABLE_TEST_HOOKS=old;}}
  if(confirmed&&cleanupErrors.length===0)await rm(owned,{recursive:true,force:true});
  if(cleanupErrors.length)throw new AggregateError([...(outerPrimaryError?[outerPrimaryError]:[]),...cleanupErrors],'Windows query diagnostic or final owned cleanup failed');
 }
});
