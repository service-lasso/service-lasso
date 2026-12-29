import assert from 'node:assert/strict';
import {mkdtemp,rm,mkdir,readFile,writeFile,cp,symlink,readdir} from 'node:fs/promises';
import path from 'node:path';
import {tmpdir} from 'node:os';
import {pathToFileURL} from 'node:url';
import {spawnSync} from 'node:child_process';
import {instrumentIdentity,instrumentSupervisor} from './instrument.mjs';
async function main(){
const repository=process.argv[2];assert.ok(repository&&path.isAbsolute(repository));
const owned=await mkdtemp(path.join(repository,'.lasso-attempt-controls-'));
try{
 await cp(path.join(repository,'dist'),path.join(owned,'dist'),{recursive:true});
 await writeFile(path.join(owned,'package.json'),'{"type":"module"}');
 const identity=path.join(owned,'dist/runtime/process/identity.js'),supervisor=path.join(owned,'dist/runtime/execution/supervisor.js');
 const sinkUrl=new URL('./attempt-sink.mjs',import.meta.url).href;
 const oldIdentity=await readFile(identity,'utf8'),oldSupervisor=await readFile(supervisor,'utf8');
 for(const source of [oldIdentity.replace(/\r?\n/g,'\n'),oldIdentity.replace(/\r?\n/g,'\r\n')])assert.ok(instrumentIdentity(source,sinkUrl).includes('qualificationObserve'));
 for(const source of [oldSupervisor.replace(/\r?\n/g,'\n'),oldSupervisor.replace(/\r?\n/g,'\r\n')])assert.ok(instrumentSupervisor(source).includes('qualificationPhase'));
 await writeFile(identity,instrumentIdentity(oldIdentity,sinkUrl));await writeFile(supervisor,instrumentSupervisor(oldSupervisor));
 const sink=await import(sinkUrl),{inspectWindowsProcessTree}=await import(pathToFileURL(identity).href);
 const output=path.join(owned,'output');await mkdir(output);
 process.env.SERVICE_LASSO_QUALIFICATION_QUERY_SCOPE='selected';process.env.SERVICE_LASSO_QUALIFICATION_QUERY_ENABLED='1';process.env.SERVICE_LASSO_QUALIFICATION_ATTEMPT_DIR=output;
 const root={pid:4342,createdAt:'2026-07-18T01:02:03.456Z',executablePath:'C:\\private\\node.exe',commandHash:'private-command'};
 const receipt='{"CommandQueryHeldHandleState":"still_active_or_259","CommandQueryArchitectureRelation":"same"}';
 const absent={stdout:'{"Status":"tree","RootStatus":"not_running","Processes":[]}'};
 function closed(options){options.onPhase?.('spawned');options.onPhase?.('exited');options.onPhase?.('stdio_closed');}
 async function rows(){await sink.flushControlledWrites();const names=await readdir(output);const values=[];for(const name of names){values.push(JSON.parse(await readFile(path.join(output,name),'utf8')));await rm(path.join(output,name));}return values.sort((a,b)=>a.inspection-b.inspection||a.attempt-b.attempt);}
 let calls=0;
 await assert.rejects(inspectWindowsProcessTree(root,{qualificationPhase:'initial_tree_inspection',deadlineMs:Date.now()+150,runCommand:async (_c,_a,options)=>{calls++;closed(options);return {exitCode:138,stdout:receipt};}}));
 let values=await rows();let attempts=values.filter(x=>x.kind==='windows-tree-completed-partial');assert.ok(attempts.length>=1);assert.ok(attempts.every(x=>x.phase==='initial_tree_inspection'&&x.reason==='descendant_command_partial_copy'&&x.held==='still_active_or_259'&&x.architecture==='same'));assert.equal(attempts[0].attempt,1);
 calls=0;
 await assert.rejects(inspectWindowsProcessTree(root,{qualificationPhase:'stabilized_tree_inspection',deadlineMs:Date.now()+150,runCommand:async (_c,_a,options)=>{calls++;if(calls===1){closed(options);return {exitCode:138,stdout:receipt};}options.onPhase?.('spawned');return await new Promise((_resolve,reject)=>options.signal.addEventListener('abort',()=>reject(new Error('aborted')),{once:true}));}}),error=>{assert.equal(error.windowsTreeInspection?.windowsTreeInspectionCommandQueryHeldHandleState,undefined);return true;});
 values=await rows();attempts=values.filter(x=>x.kind==='windows-tree-completed-partial');const terminal=values.find(x=>x.kind==='windows-tree-terminal');assert.equal(attempts.length,1);assert.equal(attempts[0].attempt,1);assert.equal(attempts[0].phase,'stabilized_tree_inspection');assert.ok(terminal);assert.equal(terminal.lastReason,'descendant_command_partial_copy');assert.equal(terminal.lastMatchesCurrent,false);assert.equal(terminal.resultCompleted,false);
 await assert.rejects(inspectWindowsProcessTree(root,{qualificationPhase:'initial_tree_inspection',deadlineMs:Date.now()+80,runCommand:async (_c,_a,options)=>{closed(options);return {exitCode:138,stdout:'malformed'};}}));
 values=await rows();attempts=values.filter(x=>x.kind==='windows-tree-completed-partial');assert.ok(attempts.length>=1&&attempts.every(x=>x.held===null&&x.architecture===null));
 await assert.rejects(inspectWindowsProcessTree(root,{qualificationPhase:'initial_tree_inspection',deadlineMs:Date.now()+80,runCommand:async (_c,_a,options)=>{options.onPhase?.('spawned');return {exitCode:138,stdout:receipt};}}));values=await rows();assert.equal(values.filter(x=>x.kind==='windows-tree-completed-partial').length,0);
 await inspectWindowsProcessTree(root,{qualificationPhase:'initial_tree_inspection',runCommand:async (_c,_a,options)=>{closed(options);return absent;}});assert.equal((await rows()).length,0);
 delete process.env.SERVICE_LASSO_QUALIFICATION_QUERY_ENABLED;
 await assert.rejects(inspectWindowsProcessTree(root,{qualificationPhase:'initial_tree_inspection',deadlineMs:Date.now()+80,runCommand:async (_c,_a,options)=>{closed(options);return {exitCode:138,stdout:receipt};}}));assert.equal((await rows()).length,0);
 process.env.SERVICE_LASSO_QUALIFICATION_QUERY_ENABLED='1';
 const unavailable=path.join(owned,'missing','attempts');process.env.SERVICE_LASSO_QUALIFICATION_ATTEMPT_DIR=unavailable;
 let observedOriginal;try{await inspectWindowsProcessTree(root,{qualificationPhase:'initial_tree_inspection',deadlineMs:Date.now()+80,runCommand:async (_c,_a,options)=>{closed(options);return {exitCode:138,stdout:receipt};}});}catch(error){observedOriginal=error;}await sink.flushControlledWrites();assert.equal(observedOriginal?.windowsNativeInspectionFailure,'descendant_command_partial_copy');process.env.SERVICE_LASSO_QUALIFICATION_ATTEMPT_DIR=output;
 const sentinel=new Error('sentinel');await assert.rejects(inspectWindowsProcessTree(root,{qualificationPhase:'initial_tree_inspection',runCommand:async()=>{throw sentinel;}}),error=>error===sentinel);assert.equal((await rows()).length,0);
 await assert.rejects(inspectWindowsProcessTree(root,{qualificationPhase:'unknown',deadlineMs:Date.now()+80,runCommand:async (_c,_a,options)=>{closed(options);return {exitCode:138,stdout:receipt};}}));assert.equal((await rows()).length,0);
 const childCode=`import {openInspection,observeAttempt,flushControlledWrites} from ${JSON.stringify(sinkUrl)};const id=openInspection('initial_tree_inspection');observeAttempt(id,'initial_tree_inspection',1,'descendant_command_partial_copy',null);await flushControlledWrites();`;
 for(let i=0;i<2;i++){const child=spawnSync(process.execPath,['--input-type=module','-e',childCode],{env:process.env,stdio:'ignore'});assert.equal(child.status,0);}
 values=await rows();assert.equal(values.length,2);assert.notEqual(values[0].namespace,values[1].namespace);assert.equal(values[0].inspection,1);assert.equal(values[1].inspection,1);
 sink.observeAttempt(0,'initial_tree_inspection',1,'descendant_command_partial_copy',null);sink.observeAttempt(1001,'initial_tree_inspection',1,'descendant_command_partial_copy',null);sink.observeAttempt(1,'initial_tree_inspection',1001,'descendant_command_partial_copy',null);sink.observeAttempt(1,'unknown',1,'descendant_command_partial_copy',null);await sink.flushControlledWrites();assert.equal((await rows()).length,0);
 console.log('PASS controlled same-attempt attribution, stale suppression, malformed receipt, incomplete native result, success, scope and error preservation');
}finally{await rm(owned,{recursive:true,force:true});}
}
try{await main();}catch{console.error('manual attempt controls failed');process.exitCode=1;}
