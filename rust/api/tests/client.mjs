// Unchanged SDK against a real no-Node gateway and policy worker.
import {Client} from '@modelcontextprotocol/sdk/client/index.js';
import {StreamableHTTPClientTransport} from '@modelcontextprotocol/sdk/client/streamableHttp.js';
import {spawn} from 'node:child_process';
import {randomBytes} from 'node:crypto';
import {mkdtemp, mkdir, writeFile, rm} from 'node:fs/promises';
import {join, resolve} from 'node:path';
import {once} from 'node:events';
import {tmpdir} from 'node:os';
import {createInterface} from 'node:readline';
import assert from 'node:assert/strict';

const bin=resolve(process.argv[2]);
const root=await mkdtemp(join(tmpdir(),'native-client-'));
const key=()=>randomBytes(32).toString('hex');
const admin=key(), observer=key(), token=key(), sentinel=key();
const work=join(root,'work'), services=join(root,'services');
await mkdir(work,{mode:0o700});
await mkdir(join(services,'demo'),{recursive:true});
await writeFile(join(services,'demo','service.json'), JSON.stringify({
  id:'demo', name:'Demo '+root, description:work+' token='+sentinel, version:bin+'/fixture', executable:join(bin,'lasso-process-fixture'),args:['sleep'],
  env:{PRIVATE_VALUE:sentinel}
}));
const proc=spawn(join(bin,'lasso-gateway'),[work,services,join(bin,'lasso-process-custodian'),join(bin,'lasso-api')],{
  env:{PATH:'',SERVICE_LASSO_API_TOKEN:admin,LASSO_OBSERVER_TOKEN:observer,LASSO_MCP_READ_TOKEN:token},
  stdio:['pipe','pipe','inherit']
});
const exit=once(proc,'exit');
const client=new Client({name:'native-compat',version:'1.0.0'});
try {
  const lines=createInterface({input:proc.stdout});
  const [line]=await once(lines,'line',{signal:AbortSignal.timeout(10000)});
  const url=new URL('/api/mcp',JSON.parse(line).api);
  const denied=await fetch(url,{method:'POST',headers:{'x-service-lasso-admin-token':admin,'content-type':'application/json'},body:'{}'});
  assert.equal(denied.status,401);
  await client.connect(new StreamableHTTPClientTransport(url,{requestInit:{headers:{authorization:'Bearer '+token}}}));
  const {tools}=await client.listTools();
  assert.equal(tools.length,4);
  for(const tool of tools){
    const result=await client.callTool({name:tool.name,arguments:tool.name.endsWith('get_service')?{serviceId:'demo'}:{}});
    assert.ok(!result.isError,tool.name);
    assert.equal(result.structuredContent.contractVersion,'service-lasso-mcp.v1');
    const text=JSON.stringify(result);
    for(const hidden of [sentinel,root,bin,admin,observer,token])assert.ok(!text.includes(hidden));
  }
  const unsupported=await client.callTool({name:'service_lasso_start_service',arguments:{serviceId:'demo'}});
  assert.equal(unsupported.isError,true);
  const {resources}=await client.listResources();
  for(const {uri} of resources){
    const {contents}=await client.readResource({uri});
    const value=JSON.parse(contents[0].text);
    assert.equal(value.services.length,1);
  }
  const deps=await client.readResource({uri:'servicelasso://services/demo/dependencies'});
  const diagnostics=JSON.parse(deps.contents[0].text);
  assert.equal(diagnostics.summary.blockedServices,1);
  assert.equal(diagnostics.services[0].blockingReason,'not_configured');
  const requested=await client.readResource({uri:'servicelasso://services/demo'});
  const service=JSON.parse(requested.contents[0].text).service;
  assert.equal(service.lifecycle.running,false);
  for(const field of ['name','description','version'])assert.equal(service[field],'[REDACTED]');
  console.log('PASS unchanged MCP SDK, 4 read tools, resource reads, denied mutation and redaction');
} finally {
  await client.close();
  proc.stdin.end();
  const [code]=await exit;
  assert.equal(code,0);
  await rm(root,{recursive:true,force:true});
}
