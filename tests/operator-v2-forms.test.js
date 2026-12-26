import assert from 'node:assert/strict';
import { mkdir, readFile, rm, writeFile } from 'node:fs/promises';
import path from 'node:path';
import test from 'node:test';
import { getServiceStatePaths } from '../dist/runtime/state/paths.js';
import { readGuardedConfirmationParameters } from '../dist/runtime/operator/mcp-guarded-actions.js';
import { startApiServer } from '../dist/server/index.js';
import { resetLifecycleState } from "../dist/runtime/lifecycle/store.js";
import { makeTempServicesRoot, writeManifest } from './test-helpers.js';

const forms = ['config-form', 'setup-form', 'action-form', 'update-form', 'removal-form'];
const remote = { 'x-service-lasso-internal-proxy': 'serviceadmin', 'x-service-lasso-proxy': 'serviceadmin',
  'x-service-lasso-trusted-ingress': 'serviceadmin-loopback', 'x-service-lasso-client-address': '192.0.2.1' };

async function fixture() {
  const root = await makeTempServicesRoot('operator-v2-forms-');
  const serviceRoot = path.join(root.servicesRoot, 'operator-e2e');
  await writeManifest(root.servicesRoot, 'operator-e2e', { id: 'operator-e2e', name: 'Operator fixture', description: 'Typed operator form fixture',
    enabled: true, autostart: false, files: { enabled: true },
    env: { PRIVATE_SENTINEL: 'PRIVATE_VALUE_2025' },
    setup: { steps: { 'write-marker': { description: 'Write the owned proof marker', rerun: 'always',
      executable: process.execPath, args: ['-e', "require('node:fs').writeFileSync('setup-marker.txt','done')"] } } },
    actions: { 'inspect-marker': { description: 'Inspect the proof marker', command: process.execPath } },
    updates: { enabled: false, mode: 'disabled' },
  });
  const runtime = await startApiServer({ port: 0, ...root, autostart: false });
  const request = async (suffix, body, headers = {}) => {
    const response = await fetch(runtime.url + suffix, { headers: { ...headers, ...(body === undefined ? {} : { 'content-type': 'application/json' }) },
      ...(body === undefined ? {} : { method: 'POST', body: JSON.stringify(body) }) });
    return { status: response.status, body: await response.json() };
  };
  return { ...root, serviceRoot, runtime, request, close: async () => { await runtime.stop(); await rm(root.tempRoot, { recursive: true, force: true }); } };
}

test('five operator forms load actual safe manifest data, reject unauthenticated reads and unknown queries', async () => {
  const f = await fixture();
  try {
    const observed = {};
    for (const suffix of forms) {
      const route = '/api/operator/v2/services/operator-e2e/' + suffix;
      const result = await f.request(route);
      assert.equal(result.status, 200, suffix);
      assert.equal(result.body.data.serviceId, 'operator-e2e');
      assert.doesNotMatch(JSON.stringify(result.body), /PRIVATE_VALUE_2025|PRIVATE_SENTINEL|\/tmp\//);
      observed[suffix] = result.body.data;
      assert.equal((await f.request(route, undefined, remote)).status, 401, suffix);
      assert.equal((await f.request(route + '?unknown=1')).status, 400, suffix);
      const viewer = { ...remote, 'x-service-lasso-zitadel-user-id': 'viewer', 'x-service-lasso-zitadel-roles': 'viewer' };
      const observer = await f.request(route, undefined, viewer);
      assert.equal(observer.status, 200, suffix);
      assert.equal(observer.body.contractVersion, 'service-lasso-operator.v2');
      if (suffix === 'removal-form') {
        assert.equal(observer.body.data.availability.reasonCode, 'permission_denied');
        assert.equal(observer.body.data.expectedRevision, null);
      }
      if (suffix === 'setup-form') {
        assert.equal(observer.body.data.steps[0].availability.reasonCode, 'permission_denied');
        assert.equal(observer.body.data.steps[0].expectedRevision, null);
      }
      if (suffix === 'config-form') assert.ok(observer.body.data.fields.every(row => row.readonly));
      if (suffix === 'action-form') {
        assert.equal(observer.body.data.actions[0].availability.reasonCode, 'permission_denied');
        assert.equal(observer.body.data.actions[0].expectedRevision, null);
      }
    }
    const config = observed['config-form'];
    assert.equal(config.fields.find(row => row.selector === 'enabled').value, true);
    assert.equal(config.fields.find(row => row.selector === 'files.enabled').value, true);
    // #2128: an actor with guarded config_patch authorization gets editable scalar fields.
    assert.ok(config.fields.every(row => !row.readonly));
    assert.equal(config.modelEpoch, (await f.request('/api/operator/v2/services/operator-e2e')).body.data.summary.modelEpoch);
    assert.equal(observed['setup-form'].steps[0].stepId, 'write-marker');
    assert.equal(observed['setup-form'].steps[0].availability.available, false);
    assert.equal(observed['setup-form'].steps[0].expectedRevision, null);
    assert.equal(observed['action-form'].actions[0].actionId, 'inspect-marker');
    // #2128: declared actions without payloads are runnable through guarded declared_action_run.
    assert.equal(observed['action-form'].actions[0].availability.available, true);
    assert.equal(observed['action-form'].actions[0].expectedRevision, observed['action-form'].definitionRevision);
    assert.equal(observed['action-form'].actions[0].declaredPermission, 'service:read');
    assert.equal(observed['update-form'].mode, 'disabled');
    assert.equal(observed['update-form'].checkStatus, 'not_checked');
    const removal = observed['removal-form'];
    const removalSupported = process.platform !== 'win32';
    assert.equal(removal.availability.available, removalSupported);
    assert.equal(removal.availability.reasonCode, removalSupported ? null : 'platform_unsupported');
    if (removalSupported) {
      assert.match(removal.expectedRevision, /^service-removal-[a-f0-9]{64}$/);
      assert.notEqual(removal.expectedRevision, removal.definitionRevision);
    } else {
      assert.equal(removal.expectedRevision, null);
    }
    assert.deepEqual(observed['removal-form'].categories.map(row => row.code), ['runtime_artifacts', 'config', 'userdata', 'backups', 'logs', 'private_recovery']);
    assert.ok(observed['removal-form'].categories.filter(row => row.code !== 'runtime_artifacts').every(row => row.disposition === 'retain'));
    assert.equal((await f.request('/api/operator/v2/services/missing/config-form')).status, 404);
  } finally { await f.close(); }
});

test('setup uses server-held step input through confirmed execution and durable readback', async () => {
  const f = await fixture();
  try {
    for (const action of ['install', 'config']) assert.equal((await f.request('/api/services/operator-e2e/' + action, { confirm: true })).status, 200);
    const route = '/api/operator/v2/services/operator-e2e';
    const form = (await f.request(route + '/setup-form')).body.data;
    const step = form.steps[0];
    assert.equal(step.availability.available, true);
    assert.equal(step.expectedRevision, form.definitionRevision);
    const input = { stepId: step.stepId, values: {}, includeManual: false, force: false };
    const previewRequest = { actionId: 'setup_step_run', definitionRevision: form.definitionRevision, expectedRevision: step.expectedRevision, input };
    const preview = await f.request(route + '/preview', previewRequest);
    assert.equal(preview.status, 200, JSON.stringify(preview.body));
    assert.equal(preview.body.data.actionId, 'setup_step_run');
    assert.deepEqual(preview.body.data.effects, ['run_setup']);
    await assert.rejects(readFile(path.join(f.serviceRoot, 'setup-marker.txt')));
    await assert.rejects(readGuardedConfirmationParameters({ workspaceRoot: f.workspaceRoot,
      authorization: { actor: { actorId: 'different-actor', clientId: 'service-lasso-tui' } },
      action: 'setup_step_run', confirmationId: preview.body.data.confirmation.id,
      confirmationPhrase: preview.body.data.confirmation.phraseKey }));
    const request = { planId: preview.body.data.planId, idempotencyKey: 'operator-setup-proof-2025',
      expectedRevision: step.expectedRevision, confirmationId: preview.body.data.confirmation.id,
      confirmationResponse: preview.body.data.confirmation.phraseKey };
    const denied = await f.request(route + '/execute', { ...request, confirmationResponse: request.confirmationResponse + 'wrong' });
    assert.notEqual(denied.status, 200);
    await assert.rejects(readFile(path.join(f.serviceRoot, 'setup-marker.txt')));
    const execution = await f.request(route + '/execute', request);
    assert.equal(execution.status, 200, JSON.stringify(execution.body));
    const operationId = execution.body.data.operation.operationId;
    let readback;
    for (let i = 0; i < 100; i++) {
      readback = await f.request('/api/operator/v2/operations/' + operationId);
      if (readback.body.data?.operation.outcome !== null) break;
      await new Promise(resolve => setTimeout(resolve, 20));
    }
    assert.equal(readback.body.data.operation.status, 'succeeded', JSON.stringify(readback.body));
    assert.equal(readback.body.data.operation.actionId, 'setup_step_run');
    assert.equal(await readFile(path.join(f.serviceRoot, 'setup-marker.txt'), 'utf8'), 'done');
    assert.equal((await f.request(route + '/setup-form')).body.data.steps[0].status, 'succeeded');
    assert.equal((await f.request(route + '/preview', { ...previewRequest, input: { ...input, values: { secret: 'private' } } })).status, 400);
    assert.equal((await f.request(route + '/preview', { ...previewRequest, input: { ...input, includeManual: true } })).status, 400);
    const confirmationsBefore = await readFile(path.join(f.workspaceRoot, '.service-lasso/mcp/guarded-actions.json'), 'utf8');
    const changed = JSON.parse(await readFile(path.join(f.serviceRoot, 'service.json'), 'utf8'));
    changed.name = 'Changed';
    await writeFile(path.join(f.serviceRoot, 'service.json'), JSON.stringify(changed));
    assert.equal((await f.request(route + '/preview', previewRequest)).status, 409);
    assert.equal(await readFile(path.join(f.workspaceRoot, '.service-lasso/mcp/guarded-actions.json'), 'utf8'), confirmationsBefore);
  } finally { await f.close(); }
});

 test('undeclared forms remain positively empty without inventing a mutation grant', async () => {
  const f = await fixture();
  try {
    await writeManifest(f.servicesRoot, 'empty-service', { id: 'empty-service', name: 'Empty', description: 'Empty declarations' });
    for (const [suffix, collection] of [['setup-form', 'steps'], ['action-form', 'actions']]) {
      const form = await f.request('/api/operator/v2/services/empty-service/' + suffix);
      assert.equal(form.status, 200);
      assert.equal(form.body.data.availability.available, true);
      assert.deepEqual(form.body.data[collection], []);
    }
  } finally { await f.close(); }
});

test('typed update form refuses corrupt persisted state without converting it to not_checked', async () => {
  const f = await fixture();
  try {
    const statePath = getServiceStatePaths(f.serviceRoot).updates;
    await mkdir(path.dirname(statePath), { recursive: true });
    await writeFile(statePath, 'corrupt-private-source');
    const response = await f.request('/api/operator/v2/services/operator-e2e/update-form');
    assert.equal(response.status, 503);
    assert.equal(response.body.error.code, 'source_corrupt');
    assert.doesNotMatch(JSON.stringify(response.body), /corrupt-private-source/);
    assert.equal(await readFile(statePath, 'utf8'), 'corrupt-private-source');
  } finally { await f.close(); }
});

test('service list and detail report passive, service-bound update facts without leaking private state', async () => {
  resetLifecycleState();
  const f = await fixture();
  try {
    const statePath = getServiceStatePaths(f.serviceRoot).updates;
    await mkdir(path.dirname(statePath), {recursive: true});
    const observe = async expected => {
      const list = await f.request('/api/operator/v2/services');
      const detail = await f.request('/api/operator/v2/services/operator-e2e');
      assert.equal(list.status, 200);
      assert.equal(detail.status, 200);
      const row = list.body.data.rows.find(r => r.serviceId === 'operator-e2e');
      const summary = detail.body.data.summary;
      assert.equal(row.installed, summary.installed);
      assert.equal(row.configured, summary.configured);
      assert.equal(row.updateStatus, expected);
      assert.equal(summary.updateStatus, expected);
      assert.doesNotMatch(JSON.stringify([list, detail]), /PRIVATE_SENTINEL/);
      return row;
    };
    const initial = await observe('not_checked');
    assert.equal(initial.installed, 'no');
    assert.equal(initial.configured, 'no');
    for (const status of ['latest', 'update_available', 'pinned', 'unavailable', 'check_failed', 'PRIVATE_SENTINEL']) {
      const raw = JSON.stringify({serviceId:'operator-e2e', lastCheck:{status, reason:'PRIVATE_SENTINEL'}});
      await writeFile(statePath, raw);
      await observe(status === 'PRIVATE_SENTINEL' ? 'unknown' : status);
      assert.equal(await readFile(statePath,'utf8'),raw);
    }
    for (const raw of ['PRIVATE_SENTINEL', JSON.stringify({serviceId:'operator-e2e',lastCheck:{status:'latest'}, output:'x'.repeat(1024*1024)}), JSON.stringify({serviceId:'other',lastCheck:{status:'latest'}})]) {
      await writeFile(statePath,raw);
      await observe('unknown');
      assert.equal(await readFile(statePath,'utf8'),raw);
    }
  } finally { await f.close(); }
});
