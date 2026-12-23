import assert from 'node:assert/strict';
import test from 'node:test';
import {fixture} from './http-fixtures.mjs';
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
