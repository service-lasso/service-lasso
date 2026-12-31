// A failed first guarded claim must never be replayed as a durable operation.
import assert from 'node:assert/strict';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { randomBytes } from 'node:crypto';
import { Client } from '@modelcontextprotocol/sdk/client/index.js';
import { StreamableHTTPClientTransport } from '@modelcontextprotocol/sdk/client/streamableHttp.js';
import { runSetupAcceptance } from './setup.mjs';
let observed;
const result=await runSetupAcceptance(process.argv[2],{
 stopAfterInitialized:true,
 onCatalog:async({catalog})=>{const demo=JSON.parse(await readFile(join(catalog,'demo/service.json'))); for(let n=0;n<256;n++){const id='capacity'+n; await mkdir(join(catalog,id)); await writeFile(join(catalog,id,'service.json'),JSON.stringify({...demo,id,name:id,autostart:false}));}},
 onInitialized:async({api,lifecycle,observer,root})=>{
  const state=join(root,'.service-lasso/native-state/state.json'); const before=await readFile(state);
  const client=new Client({name:'metrics-claim-capacity',version:'1.0.0'});
  try {
   await client.connect(new StreamableHTTPClientTransport(new URL('/api/mcp',api),{requestInit:{headers:{authorization:'Bearer '+lifecycle}}}));
   const call=async args=>client.callTool({name:'service_lasso_start_service',arguments:{serviceId:'demo',...args}});
   const preview=(await call({confirmationTtlSeconds:30})).structuredContent; assert.equal(preview.status,'preflight');
   const args={execute:true,confirmationId:preview.confirmation.id,confirmationPhrase:preview.confirmation.confirmationPhrase,idempotencyKey:randomBytes(32).toString('hex')};
   const attempt=async()=>{const value=await call(args); return {error:!!value.isError, code:JSON.parse(value.content[0].text).error?.code??null};};
   const first=await attempt(), second=await attempt(); observed={first,second};
   assert.deepEqual(first,{error:true,code:'operation_source_unavailable'});
   assert.deepEqual(second,{error:true,code:'confirmation_required'});
   const listed=await client.callTool({name:'service_lasso_list_operations',arguments:{}}); assert.equal(listed.structuredContent.operations.length,0);
   assert.deepEqual(await readFile(state),before);
   const health=await fetch(api+'/api/setup/status'); assert.equal(health.status,200);
   const list=await fetch(api+'/api/services',{headers:{authorization:'Bearer '+observer}}); assert.equal(list.status,200);
   assert.equal((await list.json()).services.find(item=>item.id==='demo').lifecycle.running,false);
  } finally {await client.close().catch(()=>{});}
 },
});
console.log(JSON.stringify({suite:'metrics-claim-capacity',ok:result.ok,qualified:false,observed,failures:result.failures})); process.exitCode=Number(!result.ok);
