// Unchanged SDK against a real no-Node gateway and policy worker.
import {Client} from './evidence.mjs';
import {StreamableHTTPClientTransport} from '@modelcontextprotocol/sdk/client/streamableHttp.js';
import {spawn} from 'node:child_process';
import {randomBytes} from 'node:crypto';
import {mkdtemp, mkdir, writeFile, rm} from 'node:fs/promises';
import {dirname, join, resolve} from 'node:path';
import {once} from 'node:events';
import {tmpdir} from 'node:os';
import {createInterface} from 'node:readline';
import assert from 'node:assert/strict';

import {getServiceRuntimeLogPaths} from '../../../dist/runtime/operator/logs.js';
import {buildMcpLogsSummaryPayload} from '../../../dist/runtime/operator/mcp.js';
import {createServiceRegistry} from '../../../dist/runtime/manager/DependencyGraph.js';

const bin=resolve(process.argv[2]);
const root=await mkdtemp(join(tmpdir(),'native-client-'));
const key=()=>randomBytes(32).toString('hex');
const admin=key(), observer=key(), token=key(), audit=key(), logToken=key(), sentinel=key();
const work=join(root,'work'), services=join(root,'services');
await mkdir(work,{mode:0o700});
await mkdir(join(services,'demo'),{recursive:true});
await writeFile(join(services,'demo','service.json'), JSON.stringify({
  id:'demo', name:'Demo '+root, description:work+' token='+sentinel, version:bin+'/fixture', executable:join(bin,'examples','log-emitter'),args:[],
  env:{PRIVATE_VALUE:sentinel}
}));
const proc=spawn(join(bin,'lasso-gateway'),[work,services,join(bin,'lasso-process-custodian'),join(bin,'lasso-api')],{
  env:{PATH:'',SERVICE_LASSO_API_TOKEN:admin,LASSO_OBSERVER_TOKEN:observer,LASSO_MCP_READ_TOKEN:token,LASSO_MCP_AUDIT_TOKEN:audit,LASSO_MCP_LOG_TOKEN:logToken},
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
  assert.equal(tools.length,11);
  for(const tool of tools){
    const result=await client.callTool({name:tool.name,arguments:/_(get_service|config_drift|recovery_status)$/.test(tool.name)?{serviceId:'demo'}:{}});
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
    if(uri.endsWith("/diagnostics")||uri.endsWith("/runtime"))assert.equal(value.runtime.serviceCount,1);
    else assert.equal(value.services.length,1);
  }
  const health=await client.readResource({uri:"servicelasso://services/demo/health"});
  const serviceHealth=JSON.parse(health.contents[0].text);
  assert.equal(serviceHealth.services[0].serviceId,"demo");
  assert.equal(serviceHealth.services[0].running,false);
  const deps=await client.readResource({uri:'servicelasso://services/demo/dependencies'});
  const diagnostics=JSON.parse(deps.contents[0].text);
  assert.equal(diagnostics.summary.blockedServices,1);
  assert.equal(diagnostics.services[0].blockingReason,'not_configured');
  const requested=await client.readResource({uri:'servicelasso://services/demo'});
  const service=JSON.parse(requested.contents[0].text).service;
  assert.equal(service.lifecycle.running,false);
  for(const field of ['name','description','version'])assert.equal(service[field],'[REDACTED]');
  const search='service_lasso_audit_search';
  assert.equal((await client.callTool({name:search,arguments:{}})).isError,true);
  const auditor=new Client({name:'native-audit',version:'1.0.0'});
  await auditor.connect(new StreamableHTTPClientTransport(url,{requestInit:{headers:{authorization:'Bearer '+audit}}}));
  try {
    assert.deepEqual((await auditor.listTools()).tools.map(t=>t.name),[search]);
    assert.deepEqual((await auditor.listResources()).resources,[]);
    assert.equal((await auditor.callTool({name:'service_lasso_list_services',arguments:{}})).isError,true);
    const read=args=>auditor.callTool({name:search,arguments:args});
    assert.equal((await read({})).structuredContent.pagination.total,0);
    for (const action of ['config','start','stop']) {
      const target=new URL('/api/services/demo/'+action,url);
      const headers={'content-type':'application/json','idempotency-key':sentinel+action};
      const request=credential=>fetch(target,{method:'POST',headers:{...headers,authorization:'Bearer '+credential},body:'{"confirm":true}'});
      assert.equal((await request(audit)).status,401);
      assert.equal((await request(admin)).status,200);
      if (action==='start') {
        const logs=new URL('/api/operator/v2/services/demo/logs',url);
        const page=async (suffix='')=>{
          const response=await fetch(logs.href+suffix,{headers:{authorization:'Bearer '+admin}});
          assert.equal(response.status,200);
          const body=await response.json();
          assert.ok(!JSON.stringify(body).includes(sentinel));
          return body.data.rows;
        };
        let rows=[];
        for(let i=0;i<60 && rows.length<2;i++){
          await new Promise(resolve=>setTimeout(resolve,50));
          rows=await page();
        }
        assert.deepEqual(rows.map(row=>row.text),['[REDACTED]','[REDACTED]']);
        const logClient=new Client({name:'native-logs',version:'1.0.0'});
        await logClient.connect(new StreamableHTTPClientTransport(url,{requestInit:{headers:{authorization:'Bearer '+logToken}}}));
        try {
          const name='service_lasso_logs_summary';
          const call=(c,args)=>c.callTool({name,arguments:{serviceId:'demo',...args}});
          assert.deepEqual((await logClient.listTools()).tools.map(t=>t.name),[name]);
          assert.deepEqual((await logClient.listResources()).resources,[]);
          for(const c of [client,auditor])assert.equal((await call(c,{})).isError,true);
          assert.equal((await logClient.callTool({name:search,arguments:{}})).isError,true);
          assert.equal((await request(logToken)).status,401);
          const serviceRoot=join(root,'reference');
          const discovered=[{manifest:{id:'demo'},serviceRoot}];
          const context={discovered,registry:createServiceRegistry(discovered)};
          const {logPath}=getServiceRuntimeLogPaths(serviceRoot);
          await mkdir(dirname(logPath),{recursive:true});
          await writeFile(logPath,rows.map(row=>JSON.stringify({level:row.stream,message:'[REDACTED]'})).join('\n')+'\n');
          for(const args of [{},{limit:1},{cursor:'1',limit:1},{cursor:'0'}]){
            const result=await call(logClient,args);
            assert.ok(!result.isError);
            for(const hidden of [sentinel,root,bin,admin,observer,token,audit,logToken])assert.ok(!JSON.stringify(result).includes(hidden));
            const expected=await buildMcpLogsSummaryPayload(context,'demo',args);
            assert.deepEqual({...result.structuredContent,generatedAt:expected.generatedAt},expected);
          }
          for(const args of [{limit:0},{limit:51},{cursor:'03'},{cursor:'3'},{serviceId:'missing'},{path:'elsewhere'}])
            assert.equal((await call(logClient,args)).isError,true);
        } finally {await logClient.close();}
        assert.deepEqual(await page('?search='+sentinel.slice(0,12)),[]);
      }
    }
    const first=(await read({serviceId:'demo',limit:1})).structuredContent;
    assert.deepEqual(first.pagination,{total:3,limit:1,nextCursor:'1'});
    assert.equal(first.events[0].action,'stop');
    const configured=(await read({action:'configure'})).structuredContent;
    assert.equal(configured.pagination.total,1);
    assert.equal(configured.events[0].outcome,'success');
    assert.ok(!JSON.stringify(configured).includes(sentinel));
    assert.equal(first.chainStatus,'unavailable');
    assert.equal((await read({cursor:'1'})).structuredContent.events[0].action,'start');
    assert.equal((await read({action:'start',outcome:'success',query:'DEMO'})).structuredContent.pagination.total,1);
    assert.equal((await read({since:'2100-01-01T00:00:00Z'})).structuredContent.pagination.total,0);
    for (const invalid of [{cursor:'03'},{cursor:'4'},{limit:0},{extra:true},{serviceId:'absent'},{since:'bad'}]){
      assert.equal((await read(invalid)).isError,true);
    }
    for(const hidden of [sentinel,root,bin,admin,observer,token,audit])assert.ok(!JSON.stringify(first).includes(hidden));
  } finally {await auditor.close();}
  console.log('PASS unchanged MCP SDK, eleven reads, separate log summary and audit search, pagination, denied access and redaction');
} finally {
  await client.close();
  proc.stdin.end();
  const [code]=await exit;
  assert.equal(code,0);
  await rm(root,{recursive:true,force:true});
}
