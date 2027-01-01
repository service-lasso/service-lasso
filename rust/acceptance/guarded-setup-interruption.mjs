// Generated-only supervised MCP setup recovery; separate from clean stdio replay.
import assert from 'node:assert/strict';
import {spawn,spawnSync} from 'node:child_process';
import {randomBytes,createHash} from 'node:crypto';
import {mkdtemp,mkdir,writeFile,readFile,readdir,rm} from 'node:fs/promises';
import {join,resolve} from 'node:path';
import {tmpdir} from 'node:os';
import {once} from 'node:events';
import {createInterface} from 'node:readline';
import {setTimeout as delay} from 'node:timers/promises';
import {Client} from '@modelcontextprotocol/sdk/client/index.js';
import {StreamableHTTPClientTransport} from '@modelcontextprotocol/sdk/client/streamableHttp.js';
import {bounded} from './http-fixtures.mjs';

const bin=resolve(process.argv[2]),root=await mkdtemp(join(tmpdir(),'guarded-setup-crash-'));
const work=join(root,'work'),catalog=join(root,'catalog'),key=()=>randomBytes(32).toString('hex');
const tool=n=>join(bin,n+(process.platform==='win32'?'.exe':''));
const config=key(),lifecycle=key(),previous=randomBytes(32);
const env={...Object.fromEntries(['SystemRoot','TEMP','TMP'].filter(k=>process.env[k]).map(k=>[k,process.env[k]])),
 PATH:'',SERVICE_LASSO_API_TOKEN:key(),LASSO_OBSERVER_TOKEN:key(),LASSO_MCP_CONFIG_TOKEN:config,LASSO_MCP_LIFECYCLE_TOKEN:lifecycle};
assert.equal(spawnSync(tool('state-fixture'),[work,'create'],{env}).status,0);
await mkdir(join(catalog,'setup'),{recursive:true});
const executable=tool('lasso-process-fixture'),pin=createHash('sha256').update(await readFile(executable)).digest('hex');
await writeFile(join(catalog,'setup','service.json'),JSON.stringify({id:'setup',name:'Setup',executable,
 setup:{nativeSubcommandsSha256:pin,steps:{prepare:{executable,args:['task-first'],outputs:['data/first']},
 slow:{executable,args:['task-next','hold-after-sync'],depend_on:['prepare'],rerun:'always'}}}}));
async function start(resume){
 const child=spawn(tool('lasso-gateway'),[work,catalog,tool('lasso-process-custodian'),tool('lasso-api')],
  {env:{...env,LASSO_SUPERVISED_HTTP:resume?'resume-v1':'start-v1'},stdio:'pipe'});
 const closed=once(child,'close');child.stderr.resume();child.stdin.write(resume?Buffer.concat([randomBytes(32),previous]):previous);
 const lines=createInterface({input:child.stdout});const ready=await bounded(Promise.race([once(lines,'line'),closed.then(()=>[])]),20000,[]);
 assert.ok(ready[0],'owner readiness');const api=new URL(JSON.parse(ready[0]).api);
 assert.equal(api.hostname,'127.0.0.1');return {child,closed,lines,api};
}
async function client(api,credential){
 const c=new Client({name:'generated-recovery',version:'1.0.0'});
 await c.connect(new StreamableHTTPClientTransport(new URL('/api/mcp',api),{requestInit:{headers:{authorization:'Bearer '+credential}}}));return c;
}
const run=(c,args)=>c.callTool({name:'service_lasso_run_setup_step',arguments:args},undefined,{timeout:30000});
const busy=e=>e?.code===-32000;
let owner=await start(false),sdk,other,clean=false;
try{
 sdk=await client(owner.api,config);
 const step={serviceId:'setup',stepId:'slow'},pre=(await run(sdk,step)).structuredContent;
 assert.equal(pre.status,'preflight');
 const invoke={...step,execute:true,confirmationId:pre.confirmation.id,confirmationPhrase:pre.confirmation.confirmationPhrase,idempotencyKey:key()};
 const pending=run(sdk,invoke).then(()=>null,()=>null);
 let effect;
 for(let n=0;n<500;n++){
  try{const base=join(work,'.service-lasso/native-state/services/run/setup');const id=(await readdir(base)).find(d=>/^[a-f0-9]{64}$/.test(d));
   effect=join(base,id,'data/effects');if(await readFile(effect,'utf8')==='x')break;
  }catch(e){if(e.code!=='ENOENT'&&!(e instanceof TypeError))throw e;}
  await delay(20);
 }
 assert.equal(await readFile(effect,'utf8'),'x');
 const activeList=sdk.callTool({name:'service_lasso_list_operations',arguments:{}},undefined,{timeout:30000})
  .then(()=> 'allowed',e=>busy(e)?'busy':'error');
 const activeObservation=await Promise.race([activeList,delay(250).then(()=> 'pending')]);
 assert.ok(['busy','pending'].includes(activeObservation),'live setup must not grant status');
 assert.ok(owner.child.kill('SIGKILL'));const killed=await bounded(owner.closed,10000,null);
 assert.ok(killed && (killed[1]==='SIGKILL'||(process.platform==='win32'&&killed[0]!==0)),'owner exit');
 owner.lines.close();await pending;await sdk.close();await activeList;
 const locator=join(work,'.service-lasso/native-instance.json'),locatorBefore=await readFile(locator);
 const direct=spawnSync(tool('lasso-gateway'),[work,catalog,tool('lasso-process-custodian'),tool('lasso-api')],
  {cwd:root,env:{...env,SERVICE_LASSO_MCP_STDIO:'1',SERVICE_LASSO_MCP_STDIO_CREDENTIAL:config,
   SERVICE_LASSO_MCP_STDIO_ACTOR:'fixture',SERVICE_LASSO_MCP_STDIO_CLIENT_ID:'fixture',
   SERVICE_LASSO_MCP_MODE:'guarded',SERVICE_LASSO_MCP_STDIO_SCOPES:'service-lasso:read,service-lasso:config:write'},input:'',timeout:15000});
 assert.equal(direct.status,1);assert.equal(direct.stdout.length,0);assert.deepEqual(await readFile(locator),locatorBefore);
 owner=await start(true);sdk=await client(owner.api,config);
 const state=join(work,'.service-lasso/native-state');
 async function durable(){
  const current=JSON.parse(await readFile(join(state,'state.json'),'utf8'));
  const accepted=JSON.parse(await readFile(join(state,'accepted.json'),'utf8'));
  assert.deepEqual(current,accepted);return current.documents['operator-operations-v1'];
 }
 const before=await durable();
 const records=Object.values(before);assert.equal(records.length,1);
 assert.equal(records[0].operation.status,'unknown_after_crash');
 const listed=(await sdk.callTool({name:'service_lasso_list_operations',arguments:{}})).structuredContent.operations;
 assert.equal(listed.length,1);const operation=listed[0];
 assert.equal(operation.action,'setup_step_run');assert.equal(operation.status,'failed');
 assert.equal(operation.summary,'Outcome unknown after supervisor exit.');
 const status=(await sdk.callTool({name:'service_lasso_operation_status',arguments:{operationId:operation.operationId}})).structuredContent.operation;
 assert.deepEqual(status,operation);
 const replay=(await run(sdk,invoke)).structuredContent;
 assert.equal(replay.status,'replayed');assert.equal(replay.ok,false);assert.equal(replay.idempotency.replayed,true);
 assert.equal(replay.safety.mutating,false);assert.equal(replay.result,null);assert.equal(replay.confirmation.status,'consumed');
 assert.equal((await run(sdk,{...invoke,stepId:'prepare'})).isError,true);
 await assert.rejects(run(sdk,{...invoke,idempotencyKey:key()}),busy);
 await assert.rejects(sdk.callTool({name:'service_lasso_cancel_operation',arguments:{operationId:operation.operationId}}),busy);
 other=await client(owner.api,lifecycle);
 await assert.rejects(other.callTool({name:'service_lasso_list_operations',arguments:{}}),busy);
 assert.equal(await readFile(effect,'utf8'),'x');assert.deepEqual(await durable(),before);
 await other.close();other=null;await sdk.close();sdk=null;owner.child.stdin.end();
 assert.deepEqual(await bounded(owner.closed,20000,null),[0,null]);owner.lines.close();
 const changed=key();env.LASSO_MCP_CONFIG_TOKEN=changed;owner=await start(false);sdk=await client(owner.api,changed);
 await assert.rejects(sdk.callTool({name:'service_lasso_list_operations',arguments:{}}),busy);
 assert.equal(await readFile(effect,'utf8'),'x');assert.deepEqual(await durable(),before);await sdk.close();sdk=null;owner.child.stdin.end();
 assert.deepEqual(await bounded(owner.closed,20000,null),[0,null]);owner.lines.close();clean=true;
 console.log(JSON.stringify({ok:true,ownUnknownStatus:true,exactReplayNonMutating:true,changedAndNewRefused:true,oneEffect:true,qualified:false}));
} finally {
 await other?.close().catch(()=>{});await sdk?.close().catch(()=>{});
 if(owner.child.exitCode===null&&owner.child.signalCode===null){owner.child.kill('SIGKILL');await bounded(owner.closed,10000,null)}
 if(clean)await rm(root,{recursive:true,force:true});else console.error('retained generated setup fixture');
}
