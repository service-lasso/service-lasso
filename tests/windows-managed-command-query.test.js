import test from 'node:test';
import assert from 'node:assert/strict';
import path from 'node:path';
import {execFileSync} from 'node:child_process';
import {mkdtemp,rm,mkdir,writeFile} from 'node:fs/promises';
import {startApiServer} from '../dist/server/index.js';
import {getLifecycleState,resetLifecycleState} from '../dist/runtime/lifecycle/store.js';
import {tmpdir} from 'node:os';
import {discoverServices} from '../dist/runtime/discovery/discoverServices.js';
import {createDirectExecutionPlan} from '../dist/runtime/providers/direct.js';
import {startManagedProcess,stopAllManagedProcesses,setManagedProcessEnrollmentHookForTests} from '../dist/runtime/execution/supervisor.js';
import {lifecycleFailureDiagnostic} from './lifecycle-failure-diagnostics.js';
import {makeTempServicesRoot,writeExecutableFixtureService} from './test-helpers.js';
const categories=new Set(['ok','not_opened','identity_unavailable','command_size','command_query','command_bounds','command_empty','command_denied','command_length_changed','command_unsupported','command_native_failure','command_result_length','command_buffer_small','command_partial_copy','command_terminating','command_unsuccessful','command_buffer_overflow','other_failure']);
test('actual Windows managed startup keeps command-query probe separate from custody', {skip:process.platform!=='win32'},async()=>{
 const owned=await mkdtemp(path.join(tmpdir(),'lasso-command-query-native-'));const old=process.env.SERVICE_LASSO_ENABLE_TEST_HOOKS;process.env.SERVICE_LASSO_ENABLE_TEST_HOOKS='1';let confirmed=false,outerPrimaryError;
 try{
  const compiler=path.join(process.env.WINDIR,'Microsoft.NET/Framework64/v4.0.30319/csc.exe'),probe=path.join(owned,'CommandQueryProbe.exe');
  try{execFileSync(compiler,['/nologo','/target:exe','/platform:anycpu','/main:ServiceLassoCommandQueryProbe',`/out:${probe}`,path.resolve('src/runtime/process/windows-process-inspector.cs'),path.resolve('tests/windows-command-query-probe.cs')],{timeout:15000,windowsHide:true});}catch{assert.fail('qualification compiler refused; no raw arguments or output emitted');}
  for(let iteration=1;iteration<=18;iteration++){
   const apiCaller=iteration>12;
   const {tempRoot,servicesRoot,workspaceRoot}=await makeTempServicesRoot('service-lasso-command-query-start-');let clean=false,apiServer,primaryError;
   try{
    if(apiCaller)resetLifecycleState();
    const {serviceRoot}=await writeExecutableFixtureService(servicesRoot,'command-query-service');
    if(apiCaller){const stateRoot=path.join(serviceRoot,'.state');await mkdir(stateRoot,{recursive:true});await writeFile(path.join(stateRoot,'install.json'),JSON.stringify({installed:true}),'utf8');await writeFile(path.join(stateRoot,'config.json'),JSON.stringify({configured:true}),'utf8');apiServer=await startApiServer({port:0,servicesRoot,workspaceRoot});}const [service]=await discoverServices(servicesRoot);let observations=null;
    setManagedProcessEnrollmentHookForTests(child=>{
     let raw;try{raw=execFileSync(probe,[String(child.pid)],{timeout:5000,windowsHide:true,encoding:'utf8',maxBuffer:65536});}catch{assert.fail('native query probe failed before producing a bounded observation');}let value;try{value=JSON.parse(raw);}catch{assert.fail('native query probe emitted invalid JSON');}assert.deepEqual(Object.keys(value).sort(),['qualificationOnly','rows']);assert.equal(value.qualificationOnly,true);assert.ok(Array.isArray(value.rows)&&value.rows.length>=1&&value.rows.length<=65);
     for(const row of value.rows){assert.deepEqual(Object.keys(row).sort(),['architecture','heldHandleState','imageClass','query','subject']);assert.ok(['root','descendant'].includes(row.subject));assert.ok(['target_node','console_host','managed_launcher','other','unknown'].includes(row.imageClass));assert.ok(categories.has(row.query));assert.ok(['still_active_or_259','exit_query_failed','confirmed_exited','unknown'].includes(row.heldHandleState));assert.ok(['same','cross','unknown'].includes(row.architecture));}observations=value;
    });
    let failed=false;
    try{
     if(apiCaller){const response=await fetch(`${apiServer.url}/api/services/command-query-service/start`,{method:'POST',headers:{'content-type':'application/json'},body:JSON.stringify({confirm:true})});await response.json();failed=response.status!==200;if(failed)console.error(lifecycleFailureDiagnostic({httpStatus:response.status,state:getLifecycleState('command-query-service')}));}
     else await startManagedProcess({service,executionPlan:createDirectExecutionPlan(service.manifest),workspaceRoot});
    }catch(error){failed=true;console.error(lifecycleFailureDiagnostic({error}));}
    if(!failed){assert.notEqual(observations,null,'successful startup requires the actual native observation');assert.equal(observations.rows.filter(row=>row.subject==='root').length,1,'exactly one root observation is required');}
    console.log(JSON.stringify({kind:'windows-command-query-probe',iteration,caller:apiCaller?'api-initial-start':'direct-managed-start',qualificationOnly:true,observerBeforeInitialGuard:true,managedStartSucceeded:!failed,observation:observations}));
    // A separate native observation never grants admission or hides a real failure.
    assert.equal(failed,false,'actual managed startup refused; closed native observation retained');
    await apiServer?.stop();apiServer=undefined;await stopAllManagedProcesses();clean=true;
   }catch(error){primaryError=error;throw error;}finally{
    setManagedProcessEnrollmentHookForTests(null);const cleanupErrors=[];
    try{await apiServer?.stop();}catch(error){cleanupErrors.push(error);}
    try{await stopAllManagedProcesses();}catch(error){cleanupErrors.push(error);}
    if(apiCaller)resetLifecycleState();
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
  }finally{if(old===undefined)delete process.env.SERVICE_LASSO_ENABLE_TEST_HOOKS;else process.env.SERVICE_LASSO_ENABLE_TEST_HOOKS=old;}
  if(confirmed&&cleanupErrors.length===0)await rm(owned,{recursive:true,force:true});
  if(cleanupErrors.length)throw new AggregateError([...(outerPrimaryError?[outerPrimaryError]:[]),...cleanupErrors],'Windows query diagnostic or final owned cleanup failed');
 }
});
