// Controlled interruption after the real durable claim and before any leaf effect.
import assert from 'node:assert/strict';
import path from 'node:path';
import {readFile} from 'node:fs/promises';
import {pathToFileURL} from 'node:url';
let input='';for await(const chunk of process.stdin){input+=chunk;assert.ok(input.length<=65536);}
const {workspace,build}=JSON.parse(input);
assert.ok(path.isAbsolute(workspace)&&path.isAbsolute(build)&&path.basename(path.dirname(workspace)).startsWith('lasso-protected-'));
assert.equal(await readFile(path.join(path.dirname(workspace),'REHEARSAL'),'utf8'),'protected-generated-only-v1\n');
const {McpOperationService}=await import(pathToFileURL(path.join(build,'runtime/operator/mcp-operations.js')));
const scopes=['service-lasso:read','service-lasso:lifecycle:write'];
const actor={kind:'local-token',actorId:'protected-claim-actor',clientId:'protected-claim-client',scopes,permissionProfile:'administrator'};
const authorization={actor,authInfo:{token:'',clientId:actor.clientId,scopes,extra:{actor}},oauth:{enabled:false,issuer:null,jwksUri:null,resource:null,audience:null,allowedOrigins:[]}};
const service=new McpOperationService({workspaceRoot:workspace,requestBudgetMs:25,afterDurableClaim:async operation=>{
  setInterval(()=>{},1000);
  process.stdout.write(JSON.stringify({stage:'claimed',operationId:operation.operationId})+'\n');
  await new Promise(()=>{});
}});
await service.submit({authorization,action:'service_restart',targetIds:['protected-demo'],cancellationSupported:false,alwaysAccept:true,
  guardedExecutionId:'a'.repeat(64),requestFingerprint:'b'.repeat(64),deduplicateByGuardedExecution:true,
  execute:async()=>{throw new Error('controlled pre-effect pause was bypassed');}});
throw new Error('active claim unexpectedly completed');
