import assert from 'node:assert/strict';
import {spawnSync} from 'node:child_process';
import {randomBytes} from 'node:crypto';
import {mkdir,mkdtemp,rm,writeFile} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {join,resolve} from 'node:path';
import {Client} from '@modelcontextprotocol/sdk/client/index.js';
import {StreamableHTTPClientTransport} from '@modelcontextprotocol/sdk/client/streamableHttp.js';
import {createServiceRegistry,DependencyGraph} from '../../../dist/runtime/manager/DependencyGraph.js';
import {fixture} from '../../acceptance/http-fixtures.mjs';

const bin=resolve(process.argv[2]);
const tool=name=>join(bin,name+(process.platform==='win32'?'.exe':''));
const key=()=>randomBytes(32).toString('hex');
for(const scenario of ['implicit','pinned','ambiguous','missing','private']){
  const root=await mkdtemp(join(tmpdir(),'provider-graph-'));
  const work=join(root,'work'), services=join(root,'services');
  const token=key(), marker=key();
  const cap=scenario==='private'?'token='+marker:'runtime';
  const manifests=[
    {id:'consumer',name:'Consumer',requires:{[cap]:'>=1.0.0'},
      ...(scenario==='pinned'?{depend_on:['second']}: {})},
    {id:'worker',name:'Worker',serviceorder:1,depend_on:['first']},
    {id:'first',name:'First',provides:{[cap]:'1.2.3'},enabled:scenario!=='missing'},
    {id:'second',name:'Second',provides:{[cap]:'1.3.0'},enabled:['pinned','ambiguous'].includes(scenario)}
  ];
  await mkdir(work,{mode:0o700});
  for(const m of manifests){
    await mkdir(join(services,m.id),{recursive:true});
    await writeFile(join(services,m.id,'service.json'),JSON.stringify(m));
  }
  const args=[work,services,tool('lasso-process-custodian'),tool('lasso-api')];
  const env={PATH:'',HOME:root,SERVICE_LASSO_API_TOKEN:key(),LASSO_OBSERVER_TOKEN:key(),LASSO_MCP_READ_TOKEN:token};
  if(['ambiguous','missing'].includes(scenario)){
    const refusal=spawnSync(tool('lasso-gateway'),args,{env,encoding:'utf8',timeout:12000});
    assert.equal(refusal.status,1);
    assert.equal(refusal.stdout,'');
    assert.match(refusal.stderr,scenario==='ambiguous'?/Ambiguous provider capability/:/No installed provider/);
    await rm(root,{recursive:true,force:true});
    continue;
  }
  const owner=fixture(tool('lasso-gateway'),args,env);
  const client=new Client({name:'provider-edges',version:'1.0.0'});
  let ok=false;
  try{
    const api=await owner.ready;
    await client.connect(new StreamableHTTPClientTransport(new URL('/api/mcp',api),
      {requestInit:{headers:{authorization:'Bearer '+token}}}));
    const call=(name,args={})=>client.callTool({name,arguments:args});
    const list=await call('service_lasso_list_services');
    assert.ok(!JSON.stringify(list).includes(marker));
    assert.ok(!list.isError);
    const graph=new DependencyGraph(createServiceRegistry(manifests.map(manifest=>({manifest}))));
    for(const {id} of manifests){
      const expected=graph.getServiceDependencies(id);
      if(scenario==='private'&&id==='consumer')expected.providerRequirements[0].capability='[REDACTED]';
      const detail=await call('service_lasso_get_service',{serviceId:id});
      const resource=await client.readResource({uri:'servicelasso://services/'+id});
      assert.ok(!JSON.stringify([detail,resource]).includes(marker));
      for(const row of [list.structuredContent.services.find(s=>s.id===id),detail.structuredContent.service,
        JSON.parse(resource.contents[0].text).service]){
        assert.equal(row.lifecycle.running,false);
        for(const field of ['dependencies','dependents','providerRequirements'])
          assert.deepEqual(row[field],expected[field],scenario+' '+id+' '+field);
      }
    }
    const deps=await call('service_lasso_dependency_status',{serviceId:'consumer'});
    assert.ok(!deps.isError);
    const uri='servicelasso://services/consumer/dependencies';
    const read=JSON.parse((await client.readResource({uri})).contents[0].text);
    for(const report of [deps.structuredContent,read]){
      const service=report.services.find(s=>s.serviceId==='consumer');
      assert.deepEqual(service.dependencies.map(d=>d.serviceId),graph.getServiceDependencies('consumer').dependencies);
    }
    assert.equal((await fetch(api+'/api/health')).status,200);
    ok=true;
  }finally{
    try{await client.close();}finally{
      assert.equal(await owner.close(),true);
      if(ok)await rm(root,{recursive:true,force:true});
      else console.error('Retained provider trial',root);
    }
  }
}
console.log('PASS MCP provider reads: implicit, pinned, ambiguous, missing, private');
