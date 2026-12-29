// Manual-only generated-JS observer; no shipped source or helper mutation.
import assert from 'node:assert/strict';
import path from 'node:path';
import {spawn,execFileSync} from 'node:child_process';
import {watch} from 'node:fs';
import {mkdtemp,mkdir,readFile,writeFile} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {performance} from 'node:perf_hooks';
import {pathToFileURL} from 'node:url';
import {instrumentIdentity,instrumentSupervisor} from './instrument.mjs';
import {createAttemptStream} from './attempt-stream.mjs';
import {fixtures,gateFixture} from '../windows-query-suite-transform.mjs';
import {suiteOutcome} from '../windows-query-suite-outcome.mjs';
const lifecycle=['tests/process-ownership.test.js','tests/lifecycle-actions.test.js','tests/lifecycle-start-concurrency.test.js','tests/start-serialization.test.js','tests/process-tree-exit-race.test.js','tests/managed-process-deadline.test.js','tests/windows-tree-inspection-diagnostics.test.js','tests/windows-tree-attempt-correlation.test.js','tests/windows-tree-control-snapshot.test.js','tests/windows-filtered-lifecycle.test.js','tests/windows-confirmed-exit.test.js','tests/real-admin-browser-rollback-fixture.test.js'];
async function main(){
 if(process.platform!=='win32'||process.env.GITHUB_ACTIONS!=='true')throw new Error('Dedicated hosted Windows runner required');
 const fixture=process.env.SERVICE_LASSO_QUALIFICATION_SUITE;if(!fixtures[fixture])throw new Error('Unknown fixture');
 const owned=await mkdtemp(path.join(tmpdir(),'lasso-manual-attempt-'));
 const directory=path.join(owned,'attempts'),identity=path.resolve('dist/runtime/process/identity.js'),supervisor=path.resolve('dist/runtime/execution/supervisor.js'),suite=path.resolve(fixtures[fixture].file);
 const nativeSource=path.resolve('src/runtime/process/windows-process-inspector.cs'),nativeBinary=path.resolve('src/runtime/process/windows-process-inspector.exe'),nativeInstalled=path.resolve('dist/runtime/process/windows-process-inspector.exe');
 try{
  await mkdir(directory);
  const [sourceBefore,binaryBefore,installedBefore,identityBefore,supervisorBefore,suiteBefore]=await Promise.all([readFile(nativeSource),readFile(nativeBinary),readFile(nativeInstalled),readFile(identity,'utf8'),readFile(supervisor,'utf8'),readFile(suite,'utf8')]);
  const git=(args)=>execFileSync('git',['--no-replace-objects',...args],{stdio:['ignore','pipe','ignore'],maxBuffer:4*1024*1024});
  const head=git(['rev-parse','HEAD']).toString('ascii').trim();
  const headMatched=/^[0-9a-f]{40}$/.test(head)&&head===process.env.GITHUB_SHA;
  const nativeMatchesTracked=sourceBefore.equals(git(['show','HEAD:src/runtime/process/windows-process-inspector.cs']))&&binaryBefore.equals(git(['show','HEAD:src/runtime/process/windows-process-inspector.exe']))&&binaryBefore.equals(installedBefore);
  assert.ok(headMatched&&nativeMatchesTracked,'native tracked identity unavailable');
  const sinkUrl=new URL('./attempt-sink.mjs',import.meta.url).href;
  await writeFile(identity,instrumentIdentity(identityBefore,sinkUrl));await writeFile(supervisor,instrumentSupervisor(supervisorBefore));await writeFile(suite,gateFixture(suiteBefore,fixture));
  const env={...process.env,SERVICE_LASSO_QUALIFICATION_QUERY_SCOPE:'selected',SERVICE_LASSO_QUALIFICATION_ATTEMPT_DIR:directory,SERVICE_LASSO_INSTANCE_REGISTRY_PATH:path.join(owned,'suite-instances.json')};delete env.NODE_TEST_CONTEXT;delete env.SERVICE_LASSO_QUALIFICATION_QUERY_ENABLED;
  const started=performance.now(),phases=[],summaries=[];let invalid=false,reporterBuffer='';
  const stream=createAttemptStream(directory,fixture,value=>console.log(JSON.stringify(value)),()=>Math.round(performance.now()-started));
  const selectedFiles=fixture==='finalizer'?['tests/process-ownership.test.js','tests/registry-runtime-state.test.js']:lifecycle,extra=fixture==='finalizer'?['--test-force-exit']:[];
  const watcher=watch(directory);
  const child=spawn(process.execPath,['--test','--test-concurrency=1',...extra,`--test-reporter=${pathToFileURL(path.resolve('tests/windows-query-suite-reporter.mjs')).href}`,...selectedFiles],{env,windowsHide:true,stdio:['ignore','pipe','ignore']});
  child.stdout.setEncoding('utf8');child.stdout.on('data',chunk=>{
   if(invalid)return;reporterBuffer+=chunk;if(reporterBuffer.length>4096){invalid=true;reporterBuffer='';return;}
   let split;while((split=reporterBuffer.indexOf('\n'))>=0){
    const line=reporterBuffer.slice(0,split);reporterBuffer=reporterBuffer.slice(split+1);let value;try{value=JSON.parse(line);}catch{invalid=true;return;}
    if(value?.kind==='windows-query-suite-phase'&&JSON.stringify(Object.keys(value).sort())===JSON.stringify(['fixture','kind','phase'])&&value.fixture===fixture&&['selected_start','selected_pass','selected_fail','selected_skip'].includes(value.phase)){phases.push(value.phase);console.log(JSON.stringify({...value,reporterDeliveryElapsedMs:Math.round(performance.now()-started)}));}
    else if(value?.kind==='windows-query-suite-summary'&&JSON.stringify(Object.keys(value).sort())===JSON.stringify(['failed','fixture','kind','passed','skipped'])&&value.fixture===fixture&&Number.isSafeInteger(value.passed)&&value.passed>=0&&Number.isSafeInteger(value.failed)&&value.failed>=0&&Number.isSafeInteger(value.skipped)&&value.skipped>=0){summaries.push(value);console.log(JSON.stringify(value));}
    else{invalid=true;return;}
   }
  });
  let pending=Promise.resolve(),delay,retries=0;
  const schedule=()=>{if(!invalid)pending=pending.then(async()=>{if(invalid)return;await stream.drain();if(stream.incomplete&&retries++<5){clearTimeout(delay);delay=setTimeout(schedule,100);}}).catch(()=>{invalid=true;});};
  watcher.on('change',()=>{if(!invalid){retries=0;clearTimeout(delay);delay=setTimeout(schedule,100);}});watcher.on('error',()=>{invalid=true;});
  const result=await new Promise(resolve=>{let done=false;const finish=(code,signal,error)=>{if(!done){done=true;resolve({code,signal,error});}};child.once('error',error=>finish(null,null,error));child.once('close',(code,signal)=>finish(code,signal,null));});
  watcher.close();clearTimeout(delay);schedule();await pending;if(reporterBuffer.length!==0)invalid=true;
  const [sourceAfter,binaryAfter,installedAfter]=await Promise.all([readFile(nativeSource),readFile(nativeBinary),readFile(nativeInstalled)]);
  const nativeUnchanged=sourceBefore.equals(sourceAfter)&&binaryBefore.equals(binaryAfter)&&installedBefore.equals(installedAfter);
  const originalOutcome=suiteOutcome({invalid:invalid||!nativeUnchanged,incomplete:stream.incomplete,code:result.code,error:result.error,summaries,phases,rootSeen:false,requireRoot:false});
  const evidence=invalid||stream.incomplete?'unobserved':stream.attemptCount||stream.terminalCount?'captured':'not_observed';
  console.log(JSON.stringify({kind:'windows-manual-attempt-result',fixture,originalOutcome,evidence,attemptCount:stream.attemptCount,terminalCount:stream.terminalCount,headMatched,nativeMatchesTracked,nativeUnchanged,elapsedMs:Math.round(performance.now()-started)}));
  assert.equal(originalOutcome,'passed','original suite failed or was unobserved');assert.equal(evidence,'not_observed','partial copy captured or evidence incomplete');
 }finally{console.log(JSON.stringify({kind:'windows-manual-attempt-disposition',disposition:'retained_until_hosted_runner_teardown',descendantDrain:'unproved'}));}
}
try{await main();}catch{console.error('manual attempt diagnostic failed');process.exitCode=1;}
