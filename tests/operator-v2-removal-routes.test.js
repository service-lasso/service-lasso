import test from 'node:test';
import assert from 'node:assert/strict';
import { mkdir, readFile, readdir, rm, stat, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { readAuditEvents } from '../dist/runtime/audit/store.js';
import { startApiServer } from '../dist/server/index.js';
import { resetLifecycleState } from '../dist/runtime/lifecycle/store.js';
import { ensureTestSecretsBrokerReady, makeTempServicesRoot, writeManifest } from './test-helpers.js';

const actionId = 'service_remove_retain_data';
const windows = process.platform === 'win32';
const base = '/api/operator/v2/services/removal-fixture';
const remote = { 'x-service-lasso-internal-proxy': 'serviceadmin', 'x-service-lasso-proxy': 'serviceadmin',
  'x-service-lasso-trusted-ingress': 'serviceadmin-loopback', 'x-service-lasso-client-address': '192.0.2.1',
  'x-service-lasso-zitadel-user-id': 'removal-viewer', 'x-service-lasso-zitadel-roles': 'viewer' };
async function fixture(extra = {}) {
  resetLifecycleState();
  const root = await makeTempServicesRoot('operator-removal-http-');
  const prior = new Map();
  for (const [key, file] of [['SERVICE_LASSO_INSTANCE_REGISTRY_PATH', 'instances.json'], ['SERVICE_LASSO_HOST_PORT_REGISTRY_PATH', 'ports.json']]) {
    prior.set(key, process.env[key]); process.env[key] = path.join(root.tempRoot, file);
  }
  const manifest = { id: 'removal-fixture', name: 'Removal fixture', description: 'Retained removal proof', version: '1.0.0',
    enabled: true, autostart: false, executable: process.execPath, args: ['-e', 'setInterval(()=>{},1000)'], healthcheck: { type: 'process' }, ...extra };
  await writeManifest(root.servicesRoot, manifest.id, manifest);
  const serviceRoot = path.join(root.servicesRoot, manifest.id);
  const artifacts = ['config/settings.json', 'userdata/customer.txt', 'backups/original.bin', 'logs/run.log', 'private-recovery/recovery.json', 'runtime/old-artifact.bin'];
  for (const file of artifacts) { await mkdir(path.dirname(path.join(serviceRoot, file)), { recursive: true }); await writeFile(path.join(serviceRoot, file), `PRIVATE_REMOVAL_CANARY:${file}`); }
  await ensureTestSecretsBrokerReady(root.workspaceRoot);
  const options = { port: 0, ...root, autostart: false, monitor: true, updateScheduler: true,
    monitorIntervalMs: 60_000, updateSchedulerIntervalMs: 60_000 };
  let runtime = await startApiServer(options);
  const call = async (route, body, headers = {}) => {
    const response = await fetch(runtime.url + route, { headers: { 'content-type': 'application/json', ...headers },
      ...(body === undefined ? {} : { method: 'POST', body: JSON.stringify(body) }) });
    const text = await response.text();
    if (route.startsWith('/api/operator/v2/')) {
      assert.ok(!text.includes('PRIVATE_REMOVAL_CANARY'), 'public result must not disclose retained bytes');
      assert.ok(!text.includes(root.tempRoot), 'public result must not disclose retained paths');
    }
    return { status: response.status, body: JSON.parse(text) };
  };
  const close = async () => { await runtime.stop(); resetLifecycleState(); for (const [key, value] of prior) { if (value === undefined) delete process.env[key]; else process.env[key] = value; } await rm(root.tempRoot, { recursive: true, force: true }); };
  // The real managed start/stop path records and settles process custody.
  try {
    assert.equal((await call('/api/services/removal-fixture/start', { confirm: true })).status, 200);
    assert.equal((await call('/api/services/removal-fixture/stop', { confirm: true })).status, 200);
  } catch (error) {
    await close();
    throw error;
  }
  const form = async () => { const result = await call(base + '/removal-form'); assert.equal(result.status, 200); return result.body.data; };
  const preview = async () => { const f = await form(); const result = await call(base + '/preview', { actionId, definitionRevision: f.definitionRevision, expectedRevision: f.expectedRevision, input: { retainData: true } }); assert.equal(result.status, 200); return result.body.data; };
  const execution = (plan, key) => ({ actionId, planId: plan.planId, expectedRevision: plan.expectedRevision, idempotencyKey: key,
    confirmationId: plan.confirmation.id, confirmationResponse: plan.confirmation.phrase ?? plan.confirmation.phraseKey, confirm: true });
  return { ...root, manifest, serviceRoot, artifacts, call, form, preview, execution, close,
    schedulerReadback: async () => [await runtime.monitor.runOnce(), await runtime.updateScheduler.runOnce()],
    restart: async () => { await runtime.stop(); runtime = await startApiServer(options); },
  };
}
async function completed(f, id) {
  for (let n = 0; n < 150; n++) {
    const result = await f.call('/api/operator/v2/operations/' + id);
    assert.equal(result.status, 200);
    if (['succeeded', 'failed', 'cancelled', 'skipped', 'unknown_after_crash'].includes(result.body.data.operation.status)) return result.body.data.operation;
    await delay(50);
  }
  assert.fail('removal did not reach a terminal state');
}

test('#1543 removal retains the complete service tree, disappears from both projections and replays after disappearance', { skip: windows }, async () => {
  const f = await fixture();
  try {
    const form = await f.form();
    assert.deepEqual(form.categories.map(row => row.code), ['runtime_artifacts', 'config', 'userdata', 'backups', 'logs', 'private_recovery']);
    assert.equal(form.categories[0].disposition, 'eligible_remove');
    assert.ok(form.categories.slice(1).every(row => row.disposition === 'retain'));
    assert.equal(form.availability.available, true); assert.equal(typeof form.expectedRevision, 'string');
    const plan = await f.preview(); assert.equal(plan.confirmation.required, true);
    assert.deepEqual(plan.effects, ['detach_registration', 'remove_eligible_artifact', 'retain_data', 'retain_recovery']);
    const previouslyInstalled = await f.call('/api/operator/v2/installed');
    assert.ok(previouslyInstalled.body.data.rows.some(row => row.serviceId === f.manifest.id));
    const request = f.execution(plan, 'core-1543-retained-removal');
    const result = await f.call(base + '/execute', request);
    assert.equal(result.status, 200);
    const id = result.body.data.operation.operationId;
    assert.equal((await completed(f, id)).status, 'succeeded');
    await assert.rejects(stat(f.serviceRoot), { code: 'ENOENT' });
    const retainedRoot = path.join(f.servicesRoot, '.service-lasso-removed');
    const entries = await readdir(retainedRoot); assert.equal(entries.length, 1);
    const retained = path.join(retainedRoot, entries[0], 'service');
    for (const file of f.artifacts) assert.equal(await readFile(path.join(retained, file), 'utf8'), `PRIVATE_REMOVAL_CANARY:${file}`);
    assert.equal(JSON.parse(await readFile(path.join(retained, 'service.json'), 'utf8')).id, f.manifest.id);
    if (process.platform !== 'win32') assert.equal((await stat(path.dirname(retained))).mode & 0o077, 0);
    assert.equal((await f.call(base)).status, 404);
    const v2 = await f.call('/api/operator/v2/services'); assert.ok(!v2.body.data.rows.some(row => row.serviceId === f.manifest.id || row.id === f.manifest.id));
    const installed = await f.call('/api/operator/v2/installed');
    assert.equal(installed.status, 200);
    assert.ok(!installed.body.data.rows.some(row => row.serviceId === f.manifest.id));
    const legacy = await f.call('/api/services'); assert.ok(!JSON.stringify(legacy.body).includes('removal-fixture'));
    const replay = await f.call(base + '/execute', request); assert.equal(replay.status, 200);
    assert.equal(replay.body.data.operation.operationId, id);
    assert.equal((await readdir(retainedRoot)).length, 1);
    const changed = await f.call(base + '/execute', { ...request, expectedRevision: 'changed-revision' }); assert.equal(changed.status, 409);
    assert.deepEqual(await f.schedulerReadback(), [[], []]);
    await assert.rejects(stat(f.serviceRoot), { code: 'ENOENT' });
    const { events } = await readAuditEvents({ workspaceRoot: f.workspaceRoot });
    assert.ok(events.some(row => row.action === 'mcp.operation.succeeded' && row.metadata?.action === actionId));
    assert.ok(events.some(row => row.action === 'permission.decision' && row.subject === actionId && row.metadata?.confirmed === true));
    await f.restart();
    assert.equal((await completed(f, id)).status, 'succeeded');
    assert.equal((await f.call(base + '/execute', request)).body.data.operation.operationId, id);
    assert.equal((await f.call(base)).status, 404);
  } finally { await f.close(); }
});

test('#1543 removal requires both confirmation bindings and rejects stale definition and state revisions', { skip: windows }, async () => {
  const f = await fixture();
  try {
    const plan = await f.preview(); const request = f.execution(plan, 'core-1543-confirmation-proof');
    for (const change of [{ confirm: false }, { confirmationResponse: 'incorrect confirmation' }, { confirmationId: 'wrong-confirmation' }]) {
      const denied = await f.call(base + '/execute', { ...request, ...change }); assert.ok(denied.status >= 400);
      assert.ok((await stat(f.serviceRoot)).isDirectory());
    }
    const form = await f.form();
    const stale = await f.call(base + '/preview', { actionId, definitionRevision: 'stale-definition', expectedRevision: form.expectedRevision, input: { retainData: true } });
    assert.equal(stale.status, 409);
    await writeFile(path.join(f.serviceRoot, 'service.json'), JSON.stringify({ ...f.manifest, description: 'Changed after approval' }));
    const changed = await f.call(base + '/execute', { ...request, idempotencyKey: 'core-1543-stale-definition' });
    assert.equal(changed.status, 409, JSON.stringify(changed));
    assert.ok((await stat(f.serviceRoot)).isDirectory());
  } finally { await f.close(); }
});

test('#1543 read-only actors receive no executable removal binding and request grammar stays closed', { skip: windows }, async () => {
  const f = await fixture();
  try {
    const reader = await f.call(base + '/removal-form', undefined, remote);
    assert.equal(reader.status, 200); assert.equal(reader.body.data.expectedRevision, null);
    assert.equal(reader.body.data.availability.reasonCode, 'permission_denied');
    const form = await f.form();
    assert.equal((await f.call(base + '/preview', { actionId, expectedRevision: form.expectedRevision, definitionRevision: form.definitionRevision }, remote)).status, 403);
    assert.equal((await f.call(base + '/removal-form?unknown=1')).status, 400);
    const preview = { actionId, expectedRevision: form.expectedRevision, definitionRevision: form.definitionRevision };
    for (const input of [undefined, { retainData: false }, { retainData: true, retainedPath: '/arbitrary' }]) {
      assert.equal((await f.call(base + '/preview', { ...preview, input })).status, 400);
    }
    assert.equal((await f.call(base + '/preview', { ...preview, input: { retainData: true }, retainedPath: '/arbitrary' })).status, 400);
    assert.ok((await stat(f.serviceRoot)).isDirectory());
  } finally { await f.close(); }
});

test('#1543 real running service blocks removal until stopped', { skip: windows }, async () => {
  const f = await fixture();
  try {
    const started = await f.call('/api/services/removal-fixture/start', { confirm: true });
    assert.equal(started.status, 200, JSON.stringify(started));
    const running = await f.form(); assert.equal(running.availability.available, false); assert.equal(running.availability.reasonCode, 'service_running'); assert.equal(running.expectedRevision, null);
    assert.equal((await f.call('/api/services/removal-fixture/stop', { confirm: true })).status, 200);
    assert.equal((await f.form()).availability.available, true);
  } finally { await f.close(); }
});

test('#1543 dependent registrations block removal without touching either service', async () => {
  const f = await fixture();
  try {
    await writeManifest(f.servicesRoot, 'dependent-fixture', { id: 'dependent-fixture', name: 'Dependent fixture', description: 'Requires the removal fixture', version: '1.0.0',
      enabled: true, autostart: false, depend_on: ['removal-fixture'], executable: process.execPath, args: ['-e', 'process.exit(0)'] });
    const blocked = await f.form();
    assert.equal(blocked.availability.available, false); assert.equal(blocked.availability.reasonCode, 'service_has_dependents');
    assert.equal(blocked.expectedRevision, null);
    assert.ok((await stat(f.serviceRoot)).isDirectory());
    assert.ok((await stat(path.join(f.servicesRoot, 'dependent-fixture'))).isDirectory());
  } finally { await f.close(); }
});

test('#1543 Windows removal fails closed before exposing a custody grant', { skip: !windows }, async () => {
  const f = await fixture();
  try {
    const form = await f.form();
    assert.equal(form.availability.reasonCode, 'platform_unsupported');
    assert.equal(form.expectedRevision, null);
    assert.ok((await stat(f.serviceRoot)).isDirectory());
  } finally { await f.close(); }
});
