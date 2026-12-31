import assert from 'node:assert/strict';
import test from 'node:test';
import {fixture,bounded} from './http-fixtures.mjs';
const start=source=>fixture(process.execPath,['-e',source],{}, {startupMs:500,shutdownMs:100,killMs:1000});
test('early exit cannot strand readiness',async()=>{
  const child=start('process.exit(0)');
  await assert.rejects(child.ready,/readiness/);
  assert.equal(await child.close(),true);
});
test('missing readiness and hung child are bounded and retain custody',async()=>{
  const child=start('setInterval(()=>{},1000)');
  await assert.rejects(child.ready,/readiness/);
  assert.equal(await child.close(),false);
});
test('foreign endpoint is rejected before returning generated identity destination',async()=>{
  const child=start('console.log(JSON.stringify({api:"http://example.com:80"}));process.stdin.resume()');
  await assert.rejects(child.ready,/loopback/);
  assert.equal(await child.close(),true);
});
test('ready fixture ignoring EOF is force-stopped without clean closure claim',async()=>{
  const child=start('console.log(JSON.stringify({api:"http://127.0.0.1:1234"}));setInterval(()=>{},1000)');
  assert.equal(await child.ready,'http://127.0.0.1:1234');
  assert.equal(await child.close(),false);
});

test('optional observer receives current owned records without changing readiness',async()=>{
  const records=[];let received;
  const recovered=new Promise(resolve=>{received=resolve;});
  const child=fixture(process.execPath,['-e','console.log(JSON.stringify({api:"http://127.0.0.1:1234",event:"ready"}));console.log(JSON.stringify({event:"recovered"}));process.stdin.resume()'],{},
    {startupMs:500,shutdownMs:100,killMs:1000,onEvent:event=>{records.push(event);if(event.event==='recovered')received(true);}});
  try{assert.equal(await child.ready,'http://127.0.0.1:1234');assert.equal(await bounded(recovered,1000,false),true);}
  finally{assert.equal(await child.close(),true);}
  assert.deepEqual(records.map(row=>row.event),['ready','recovered']);
});
test('observer exceptions are contained and cannot authorize cleanup',async()=>{
  const child=fixture(process.execPath,['-e','console.log(JSON.stringify({api:"http://127.0.0.1:1234"}));process.stdin.resume()'],{},
    {startupMs:500,shutdownMs:100,killMs:1000,onEvent:()=>{throw new Error('private callback detail');}});
  await assert.rejects(child.ready,/^Error: fixture event observation failed$/);
  assert.equal(await child.close(),false);
});
test('observed output is bounded before unclosed lines can accumulate',async()=>{
  const child=fixture(process.execPath,['-e','process.stdout.write("x".repeat(131072));process.stdin.resume()'],{},
    {startupMs:1000,shutdownMs:100,killMs:1000,onEvent:()=>{assert.fail('oversized unclosed output must not be observed');}});
  await assert.rejects(child.ready,/observation failed/);
  assert.equal(await child.close(),false);
});
test('observer mode still refuses forced shutdown after valid events',async()=>{
  let count=0;
  const child=fixture(process.execPath,['-e','console.log(JSON.stringify({api:"http://127.0.0.1:1234"}));setInterval(()=>{},1000)'],{},
    {startupMs:500,shutdownMs:100,killMs:1000,onEvent:()=>{count++;}});
  assert.equal(await child.ready,'http://127.0.0.1:1234');
  assert.equal(await child.close(),false);assert.equal(count,1);
});
test('too many observed records cannot authorize clean fixture removal',async()=>{
  let count=0;
  const source='const http=require("node:http");const server=http.createServer((q,r)=>{for(let i=0;i<300;i++)console.log(JSON.stringify({event:"tick",i}));r.setHeader("Connection","close");r.end("ok");});server.listen(0,"127.0.0.1",()=>console.log(JSON.stringify({api:"http://127.0.0.1:"+server.address().port})));process.stdin.resume();process.stdin.on("end",()=>server.close());';
  const child=fixture(process.execPath,['-e',source],{},
    {startupMs:1000,shutdownMs:100,killMs:1000,onEvent:()=>{count++;}});
  try{const api=await child.ready;const response=await fetch(api,{signal:AbortSignal.timeout(1000)});assert.equal(await response.text(),'ok');}
  finally{assert.equal(await child.close(),false);}
  assert.equal(count,256);
});
test('intentional interruption confirms the owned child was killed',async()=>{
  const child=start('console.log(JSON.stringify({api:"http://127.0.0.1:1234"}));process.stdin.resume()');
  assert.equal(await child.ready,'http://127.0.0.1:1234');
  assert.equal(await child.interruptOwner(),true);
  assert.equal(await child.interruptOwner(),false);
});
