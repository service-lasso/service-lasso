import test from 'node:test';
import assert from 'node:assert/strict';
import http from 'node:http';
import {once} from 'node:events';
import {ownedLifecycle,verifyLoginAudit} from './admin-lifecycle.mjs';

// Controller fault injection only. Browser qualification uses a real gateway.
test('reject unknown history before launch, wrong owner and replacement epoch',async()=>{
  let writes=0;
  const row={serviceId:'demo',provenance:{source:'native-lifetime-v1',epoch:'a'.repeat(64)},
    process:{launchCount:1,stopCount:1,running:false}};
  const server=http.createServer((request,response)=>{
    if(request.method!=='GET')writes++;
    if(!row.serviceId){
      response.writeHead(503);
      response.end(JSON.stringify({error:'observability_source_unavailable',
        code:'observability_source_unavailable',
        source:{kind:'lifetime-metrics',available:false,reason:'source_unavailable'}}));
    }else response.end(JSON.stringify({services:[row]}));
  });
  server.listen(0,'127.0.0.1');
  await once(server,'listening');
  try{
    const fixture={api:'http://127.0.0.1:'+server.address().port,admin:'fixture'};
    assert.equal(await ownedLifecycle(fixture,'a'.repeat(64)),'a'.repeat(64));
    await assert.rejects(ownedLifecycle(fixture,'b'.repeat(64)),/metrics epoch changed/);
    await assert.rejects(ownedLifecycle(fixture,undefined,false,true),assert.AssertionError);
    row.process.launchCount=row.process.stopCount=0;
    assert.equal(await ownedLifecycle(fixture,undefined,false,true),'a'.repeat(64));
    await assert.rejects(ownedLifecycle(fixture,'b'.repeat(64),false,true),/metrics epoch changed/);
    row.serviceId='other';
    await assert.rejects(ownedLifecycle(fixture,'a'.repeat(64)),assert.AssertionError);
    row.serviceId=null;
    await assert.rejects(ownedLifecycle(fixture),assert.AssertionError);
    assert.equal(writes,0);
  }finally{
    const closed=once(server,'close');
    server.close();
    server.closeAllConnections();
    await closed;
  }
});

test('login audit requires both outcomes and an extra accepted reauthentication',()=>{
  verifyLoginAudit(null,{accepted:1,denied:1});
  verifyLoginAudit({accepted:1,denied:1},{accepted:3,denied:2},true);
  assert.throws(()=>verifyLoginAudit(null,{accepted:1,denied:0}));
  assert.throws(()=>verifyLoginAudit({accepted:1,denied:1},{accepted:2,denied:2},true));
  assert.throws(()=>verifyLoginAudit({accepted:-1,denied:0},{accepted:0,denied:1}));
});
