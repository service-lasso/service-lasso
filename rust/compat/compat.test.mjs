import test from 'node:test';
import assert from 'node:assert/strict';
import { readFile, readdir } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';
import { plan } from './reference.mjs';
import { compareCandidate } from './runner.mjs';

const reference = fileURLToPath(new URL('./reference.mjs', import.meta.url));
const load = async name => JSON.parse(await readFile(new URL(`./fixtures/${name}.json`, import.meta.url), 'utf8'));
const empty = { schemaVersion: 'service-lasso-rust-snapshot.v1', services: [], platform: 'linux', arch: 'x64' };
const candidate = code => [process.execPath, '--input-type=module', '-e', code];
const oracleCode = `import {plan} from ${JSON.stringify(new URL('./reference.mjs', import.meta.url).href)}; process.stdin.setEncoding('utf8');let input='';for await(const chunk of process.stdin)input+=chunk; const result=plan(JSON.parse(input));`;

for (const file of (await readdir(new URL('./fixtures/', import.meta.url))).filter(name => name.endsWith('.json')).sort()) {
  test(`R1 actual TypeScript subprocess parity: ${file}`, async () => {
    await compareCandidate([process.execPath, reference], await load(file.slice(0, -5)));
  });
}
test('R1 oracle observes error identity, ordering, field omissions and endpoint propagation', async () => {
  assert.deepEqual(plan(await load('ordering')).globalStartupOrder.ok, ['z', 'a', 'A', 'eclair', 'Éclair', 'dependent', '東京']);
  assert.match(plan(await load('cycle')).globalStartupOrder.error, /Dependency cycle detected while resolving global startup order\./);
  assert.equal(plan(await load('missing')).startupOrder.error, 'Unknown service id: absent');
  assert.equal(Object.hasOwn(plan(empty), 'startupOrder'), false);
  assert.deepEqual(plan(await load('endpoint')).endpointCutoverImpact.ok.restartOrder, ['consumer', 'downstream']);
  assert.equal(plan(await load('platforms')).platforms.ok.at(-1).selection, null);
});
for (const [name, mutation] of [
  ['missing field', 'delete result.nodes;'],
  ['extra field', 'result.extra=null;'],
  ['wrong error', "result.globalStartupOrder={error:'invented error'};"],
]) test(`R1 rejects ${name}`, async () => {
  await assert.rejects(compareCandidate(candidate(`${oracleCode}${mutation} console.log(JSON.stringify(result));`), empty), /Compatibility mismatch/);
});
test('R1 rejects reordered arrays', async () => {
  await assert.rejects(compareCandidate(candidate(`${oracleCode}result.nodes.ok.reverse();console.log(JSON.stringify(result));`), await load('ordering')), /Compatibility mismatch/);
});
test('R1 rejects invalid output', async () => {
  await assert.rejects(compareCandidate(candidate("process.stdin.resume();console.log('not json');"), empty), /invalid JSON/);
});
test('R1 rejects failed process and missing executable', async () => {
  await assert.rejects(compareCandidate(candidate('process.exit(7)'), empty), /Candidate failed \(7\)/);
  await assert.rejects(compareCandidate(['/definitely-absent-lasso-candidate'], empty), /ENOENT/);
});
test('R1 bounds execution time', async () => {
  await assert.rejects(compareCandidate(candidate('setInterval(()=>{},1000)'), empty, { timeoutMs: 100 }), /timeout/);
});
test('R1 bounds output', async () => {
  await assert.rejects(compareCandidate(candidate("console.log('x'.repeat(10000));"), empty, { maxBytes: 1000 }), /output limit/);
});
test('R1 detects candidate writes and deleted fixture bytes', async () => {
  for (const mutation of ["writeFileSync('service-action.marker','started')", "writeFileSync('fixture/snapshot.json','corrupt')", "rmSync('fixture/snapshot.json')"]) {
    await assert.rejects(compareCandidate(candidate(`import {writeFileSync,rmSync} from 'node:fs';${oracleCode}${mutation};console.log(JSON.stringify(result));`), empty), /modified isolated fixture filesystem/);
  }
});
test('R1 fixture commands remain unexecuted', async () => {
  const request = { ...empty, services: [{ id: 'sentinel', name: 'Sentinel', executable: process.execPath, args: ['-e', "require('node:fs').writeFileSync('service-action.marker','started')"] }] };
  await compareCandidate([process.execPath, reference], request);
});

test('R1 rejects missing and unknown snapshot versions', () => {
  assert.throws(() => plan({ services: [] }), /Unsupported snapshot schemaVersion/);
  assert.throws(() => plan({ ...empty, schemaVersion: 'future' }), /Unsupported snapshot schemaVersion/);
});
test('R1 preserves UTF8 split between process output chunks', async () => {
  const request = { ...empty, services: [{ id: '東京', name: 'Éclair' }] };
  await compareCandidate(candidate(`${oracleCode}const bytes=Buffer.from(JSON.stringify(result));for(let i=0;i<bytes.length;i++){process.stdout.write(bytes.subarray(i,i+1));await new Promise(resolve=>setTimeout(resolve,1));}`), request);
});
