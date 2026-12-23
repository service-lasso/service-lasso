// One client and login for the full trial. Secrets travel only over private stdin.
import assert from 'node:assert/strict';
import {createInterface} from 'node:readline';
import {Client} from '@modelcontextprotocol/sdk/client/index.js';
import {StreamableHTTPClientTransport} from '@modelcontextprotocol/sdk/client/streamableHttp.js';

const lines=createInterface({input:process.stdin})[Symbol.asyncIterator]();
const take=async()=>JSON.parse((await lines.next()).value);
const {api,admin,read,pid}=await take();
assert.match(api,/^http:\/\/127\.0\.0\.1:\d+$/);
const client=new Client({name:'channel-continuity',version:'1.0.0'});
const login=await fetch(api+'/api/runtime/auth/local',{method:'POST',redirect:'error',
  headers:{'content-type':'application/json',origin:api},signal:AbortSignal.timeout(5000),
  body:JSON.stringify({method:'token',token:admin})});
assert.equal(login.status,200);
const session=(await login.json()).session.token;
assert.ok(session && session!==admin);
try {
  await client.connect(new StreamableHTTPClientTransport(new URL('/api/mcp',api),
    {requestInit:{headers:{authorization:'Bearer '+read}}}));
  for(const stage of ['baseline','trial-refused','activated','recovered','recovered-again','rolled-back']){
    assert.equal(await take(),stage);
    const response=await fetch(api+'/api/services',{redirect:'error',signal:AbortSignal.timeout(5000),
      headers:{'x-service-lasso-admin-token':session,origin:api}});
    assert.equal(response.status,200);
    const services=(await response.json()).services;
    assert.equal(services.length,1);
    assert.equal(services[0].id,'demo');
    assert.equal(services[0].lifecycle.pid,pid);
    const result=await client.callTool({name:'service_lasso_get_service',arguments:{serviceId:'demo'}});
    assert.ok(!result.isError);
    assert.equal(result.structuredContent.contractVersion,'service-lasso-mcp.v1');
    assert.equal(result.structuredContent.service.id,'demo');
    for(const secret of [read,admin,session]) assert.ok(!JSON.stringify(result).includes(secret));
    process.stdout.write(JSON.stringify({stage,api:true,mcp:true})+'\n');
  }
} finally {
  await client.close();
  await lines.return();
}
