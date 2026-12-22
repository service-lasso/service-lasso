// SPEC-2202 R5 / #2234: real store writes -> native verification and native writes -> real reader.
import assert from 'node:assert/strict';
import { mkdtemp, readFile, writeFile, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import { appendAuditEvent, verifyAuditFile } from '../../../dist/runtime/audit/store.js';
const binary = process.argv[2];
const root = await mkdtemp(path.join(tmpdir(), 'lasso-native-audit-'));
function native(request, succeeds = true) {
  const p = spawnSync(binary, [], { input: JSON.stringify(request), encoding: 'utf8', maxBuffer: 16 * 1024 * 1024 });
  assert.equal(p.status === 0, succeeds, p.stderr);
  return succeeds ? JSON.parse(p.stdout) : p.stderr;
}
const input = (i, service = false) => ({
  workspaceRoot: root, ...(service ? {serviceRoot: path.join(root,'service'), serviceId:'@service/test'} : {serviceId:'@service/test'}),
  eventId: `lifecycle-${i}`, now: () => new Date('2026-12-23T01:02:03.004Z'),
  source:'native-runtime', action:'service.start', actor:'native-owner', outcome:'success', statusCode:200,
  summary:'Started ☃ service\nwith "quotes" and \\ slash', correlationId:`operation-${i}`,
  metadata:{attempt:i,ready:true,services:['@service/test'],nested:{value:null}},
});
const payload = event => Object.fromEntries(Object.entries(event).filter(([key]) => !['sequence','previousHash','eventHash','chainStatus'].includes(key)));
try {
  const reference=[];
  for(let i=0;i<128;i++) reference.push(JSON.parse(JSON.stringify(await appendAuditEvent(input(i)))));
  const file=path.join(root,'.service-lasso','audit','runtime','2026-12-23.jsonl');
  const bytes=await readFile(file,'utf8');
  assert.deepEqual(native({existing:bytes}).events,reference);
  assert.equal(native({existing:bytes,event:payload(reference[127])}).line,null);
  let nativeBytes='';
  for(const event of reference) {
    const plan=native({existing:nativeBytes,event:payload(event)});
    assert.deepEqual(plan.event,event);
    nativeBytes+=plan.line;
  }
  const nativeFile=path.join(root,'native.jsonl');
  await writeFile(nativeFile,nativeBytes);
  const verified=await verifyAuditFile(nativeFile);
  assert.equal(verified.chainStatus,'verified');
  assert.deepEqual(verified.events,reference);
  // Real reference writer extends native output in the same store, preserving its last hash.
  await writeFile(file,nativeBytes);
  const extension=await appendAuditEvent(input(128));
  assert.equal(extension.sequence,129);
  assert.equal(native({existing:await readFile(file,'utf8')}).events.length,129);
  // Independent service-chain format, including scoped service IDs.
  const service=JSON.parse(JSON.stringify(await appendAuditEvent(input(0,true))));
  const serviceFile=path.join(root,'service','.state','audit','2026-12-23.jsonl');
  assert.deepEqual(native({existing:await readFile(serviceFile,'utf8')}).events,[service]);
  const different=payload(reference[0]);different.summary='contradictory';
  native({existing:bytes,event:different},false);
  native({existing:bytes.replace('Started','Tampered')},false);
  native({existing:bytes+'{bad json\n'},false);
  native({existing:'\u0085'+bytes},false);
  native({existing:'\u0085'+bytes,event:payload(reference[0])},false);
  for(const metadata of [{token:'sensitive'}, {CamelCase:1}, {'é':1}, {value:1.25}]) {
    const diagnostic=native({existing:'',event:{...payload(reference[0]),metadata}},false);
    assert.ok(!diagnostic.includes('sensitive'));
  }
  console.log('Verified real TypeScript/native bidirectional 128-event runtime and service chains, replay, extension and rejection.');
} finally { await rm(root,{recursive:true,force:true}); }
