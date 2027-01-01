// Real generated listeners and unmodified SDK clients. No input workspace.
import assert from 'node:assert/strict';
import {request as httpRequest} from 'node:http';
import {mkdir} from 'node:fs/promises';
import {join} from 'node:path';
import {Client} from '@modelcontextprotocol/sdk/client/index.js';
import {StreamableHTTPClientTransport} from '@modelcontextprotocol/sdk/client/streamableHttp.js';

async function getWithBody(api, token) {
  return await new Promise((resolve, reject) => {
    const req = httpRequest(api + '/api/mcp/info', {
      method:'GET', headers:{'x-service-lasso-admin-token':token, 'content-length':'2'},
    }, response => {
      response.resume();
      response.on('end', () => resolve(response.statusCode));
      response.on('error', reject);
    });
    req.on('error', reject);
    req.end('{}');
  });
}

async function lists(api, tokens) {
  const names = {tools:new Set(),resources:new Set(),resourceTemplates:new Set()};
  for (const token of tokens) {
    const client = new Client({name:'native-info', version:'1.0.0'});
    try {
      await client.connect(new StreamableHTTPClientTransport(new URL(api+'/api/mcp'), {
        requestInit:{headers:{authorization:'Bearer '+token}},
      }));
      for (const result of [await client.listTools(),await client.listResources(),await client.listResourceTemplates()]) {
        for (const [key, items] of Object.entries(result)) {
          assert.ok(Object.hasOwn(names,key));
          for (const row of items) names[key].add(row.name);
        }
      }
    } finally { await client.close(); }
  }
  return names;
}

export async function mcpInfo({root,bin,env,admin,observer,scoped,launch,request}) {
  const path='/api/mcp/info';
  const all = Object.values(scoped);
  for (const [label,mode,keys,status] of [
    ['guarded','guarded',scoped,200],
    ['read','read-only',scoped,200],
    ['audit','guarded',{LASSO_MCP_AUDIT_TOKEN:all[1]},200],
    ['absent','guarded',{},200],
    ['disabled','disabled',scoped,404],
    ['invalid','invalid',scoped,503],
  ]) {
    const workspace=join(root,'info-'+label);
    await mkdir(workspace,{mode:0o700});
    const api=await launch(join(bin,'lasso-gateway'),[workspace,join(root,'catalog'),join(bin,'lasso-process-custodian'),join(bin,'lasso-api')],
      {...env,SERVICE_LASSO_API_TOKEN:admin,LASSO_OBSERVER_TOKEN:observer,SERVICE_LASSO_MCP_MODE:mode,...keys});
    const info=await request(api,path+'?view=compat',observer);
    assert.equal(info.status,status,label);
    assert.equal(info.cache,'no-store');
    if(status!==200){
      assert.equal(info.body.error,status===404?'mcp_disabled':'invalid_mcp_mode');
      continue;
    }
    assert.equal(await getWithBody(api,admin),400);
    assert.equal((await request(api,path)).status,401);
    assert.equal((await request(api,path,null,'GET',{authorization:'Bearer '+all[0]})).status,401);
    assert.equal((await request(api,path,admin,'GET',{origin:'https://foreign.invalid'})).status,403);
    assert.deepEqual((await request(api,path,admin)).body,info.body);
    const admitted=mode==='read-only'?all.slice(0,3):Object.values(keys);
    const names=await lists(api,admitted);
    const reference=join(root,'info-prev-'+label);
    await mkdir(reference,{mode:0o700});
    const prev=await launch(process.execPath,[join(import.meta.dirname,'http-reference.mjs'),reference,join(root,'catalog')],
      {...env,SERVICE_LASSO_WORKSPACE_ROOT:reference,SERVICE_LASSO_LOCAL_ADMIN_TOKEN:admin,
       SERVICE_LASSO_MCP_MODE:label==='guarded'?'guarded':'read-only'});
    const reply=await request(prev,path,admin);
    assert.equal(reply.status,200);
    const expected=reply.body;
    expected.serverInfo.version=(await request(api,'/api/health',admin)).body.api.version;
    for(const [key,set] of Object.entries(names)){
      expected[key]=expected[key].filter(row=>set.has(row.name));
      assert.equal(expected[key].length,set.size);
    }
    if(!admitted.length)expected.policy.durableOperationsAvailable=false;
    assert.deepEqual(info.body,expected,label);
    if(label==='guarded')assert.equal(names.tools.size,29);
  }
}
