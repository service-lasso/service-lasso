import test from 'node:test';
import assert from 'node:assert/strict';
import { readFile, readdir, rm, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { resetLifecycleState } from '../dist/runtime/lifecycle/store.js';
import { upsertOperatorInboxItem } from '../dist/runtime/operator/inbox.js';
import { upsertOperatorActionItem } from '../dist/runtime/operator/action-queue.js';
import { startApiServer } from '../dist/server/index.js';
import { applyConfigPatchOperations, parseConfigPatchPreviewBody } from '../dist/server/operator-v2-config-patch.js';
import { makeTempServicesRoot, writeManifest } from './test-helpers.js';

// #2128: operator/v2 config apply, declared-action run and inbox/queue review mutations.
const serviceId = 'mutation-fixture';
const route = '/api/operator/v2/services/' + serviceId;
const remote = { 'x-service-lasso-internal-proxy': 'serviceadmin', 'x-service-lasso-proxy': 'serviceadmin',
  'x-service-lasso-trusted-ingress': 'serviceadmin-loopback', 'x-service-lasso-client-address': '192.0.2.1' };
const viewer = { ...remote, 'x-service-lasso-zitadel-user-id': 'review-viewer', 'x-service-lasso-zitadel-roles': 'viewer' };

async function fixture() {
  resetLifecycleState();
  const root = await makeTempServicesRoot('operator-v2-mutations-');
  const serviceRoot = path.join(root.servicesRoot, serviceId);
  await writeManifest(root.servicesRoot, serviceId, { id: serviceId, name: 'Mutation fixture', description: 'operator/v2 mutation fixture',
    enabled: true, autostart: false, env: { PRIVATE_SENTINEL: 'PRIVATE_VALUE_2128' }, healthcheck: { type: 'process' },
    monitoring: { enabled: true, intervalSeconds: 30 },
    actions: {
      'write-marker': { description: 'Write the owned action marker', command: process.execPath,
        args: ['-e', "require('node:fs').writeFileSync('action-marker.txt','ran')"] },
      'needs-running': { description: 'Needs a running service', command: process.execPath, requiredState: 'running' },
      'needs-payload': { description: 'Needs a payload', command: process.execPath, payload: { inline: true, required: true } },
    } });
  const runtime = await startApiServer({ port: 0, ...root, autostart: false, monitor: false, updateScheduler: false });
  const request = async (suffix, options = {}) => {
    const { method = options.body === undefined ? 'GET' : 'POST', body, headers = {} } = options;
    const response = await fetch(runtime.url + suffix, { method,
      headers: { ...(body === undefined ? {} : { 'content-type': 'application/json' }), ...headers },
      ...(body === undefined ? {} : { body: JSON.stringify(body) }) });
    const text = await response.text();
    let parsed; try { parsed = JSON.parse(text); } catch { parsed = text; }
    return { status: response.status, body: parsed, text };
  };
  const close = async () => { await runtime.stop(); resetLifecycleState(); await rm(root.tempRoot, { recursive: true, force: true }); };
  return { ...root, serviceRoot, request, close };
}

async function completed(f, operationId) {
  for (let attempt = 0; attempt < 200; attempt += 1) {
    const result = await f.request('/api/operator/v2/operations/' + operationId);
    assert.equal(result.status, 200, JSON.stringify(result.body));
    if (result.body.data.operation.outcome !== null) return result.body.data.operation;
    await new Promise(resolve => setTimeout(resolve, 20));
  }
  assert.fail('operation did not settle');
}

test('config patch body parsing is closed and validates declared scalar constraints', () => {
  const ok = parseConfigPatchPreviewBody({ expectedRevision: 'rev', operations: [{ op: 'set', selector: 'autostart', value: true }, { op: 'unset', selector: 'monitoring.intervalSeconds' }] });
  assert.equal(ok.operations.length, 2);
  for (const body of [
    { expectedRevision: 'rev', operations: [] },
    { expectedRevision: 'rev', operations: [{ op: 'set', selector: 'autostart', value: 'yes' }] },
    { expectedRevision: 'rev', operations: [{ op: 'set', selector: 'monitoring.intervalSeconds', value: 0 }] },
    { expectedRevision: 'rev', operations: [{ op: 'set', selector: 'updates.mode', value: 'sometimes' }] },
    { expectedRevision: 'rev', operations: [{ op: 'set', selector: 'env.PRIVATE_SENTINEL', value: 'x' }] },
    { expectedRevision: 'rev', operations: [{ op: 'set', selector: 'executable', value: '/bin/sh' }] },
    { expectedRevision: 'rev', operations: [{ op: 'set', selector: 'autostart', value: true }, { op: 'unset', selector: 'autostart' }] },
    { expectedRevision: 'rev', operations: [{ op: 'unset', selector: 'autostart', value: true }] },
    { expectedRevision: 'rev', operations: [{ op: 'add_entry', selector: 'autostart' }] },
    { expectedRevision: 'rev', operations: [{ op: 'set', selector: 'autostart', value: true }], extra: 1 },
  ]) assert.throws(() => parseConfigPatchPreviewBody(body), undefined, JSON.stringify(body));
  const draft = applyConfigPatchOperations('{"id":"x","monitoring":{"intervalSeconds":5}}', [
    { op: 'set', selector: 'restartPolicy.maxAttempts', value: 3 }, { op: 'unset', selector: 'monitoring.intervalSeconds' }]);
  assert.deepEqual(JSON.parse(draft), { id: 'x', monitoring: {}, restartPolicy: { maxAttempts: 3 } });
});

test('config patch previews without writing, refuses a wrong phrase, then applies with backup, audit and replay', async () => {
  const f = await fixture();
  try {
    const manifestPath = path.join(f.serviceRoot, 'service.json');
    const before = await readFile(manifestPath, 'utf8');
    const form = (await f.request(route + '/config-form')).body.data;
    assert.equal(form.fields.find(row => row.selector === 'autostart').readonly, false);
    const body = { expectedRevision: form.definitionRevision, operations: [
      { op: 'set', selector: 'autostart', value: true }, { op: 'set', selector: 'monitoring.intervalSeconds', value: 45 }] };

    assert.equal((await f.request(route + '/config-preview', { body, headers: viewer })).status, 403);
    assert.equal((await f.request(route + '/config-preview', { body: { ...body, expectedRevision: 'stale' } })).status, 409);
    assert.equal((await f.request(route + '/config-preview', { body: { ...body, operations: [{ op: 'set', selector: 'env.PRIVATE_SENTINEL', value: 'x' }] } })).status, 400);
    assert.equal((await f.request(route + '/config-preview', { body: { ...body, operations: [{ op: 'set', selector: 'enabled', value: true }] } })).status, 422);

    const preview = await f.request(route + '/config-preview', { body });
    assert.equal(preview.status, 200, JSON.stringify(preview.body));
    const plan = preview.body.data;
    assert.equal(plan.actionId, 'config_patch');
    assert.equal(plan.serviceId, serviceId);
    assert.equal(plan.definitionRevision, form.definitionRevision);
    assert.equal(plan.expectedRevision, form.definitionRevision);
    assert.equal(plan.modelEpoch, form.modelEpoch);
    assert.deepEqual(plan.effects, ['materialize_config']);
    assert.equal(plan.confirmation.required, true);
    assert.match(plan.confirmation.phraseKey, /^confirm config-patch [a-f0-9]{32}$/);
    assert.doesNotMatch(preview.text, /PRIVATE_VALUE_2128/);
    assert.equal(await readFile(manifestPath, 'utf8'), before, 'preview must not write');
    // The draft is never persisted; only operations and hashes are.
    const stored = await readdir(path.join(f.workspaceRoot, '.service-lasso', 'operator-v2', 'config-patch'));
    for (const file of stored) assert.doesNotMatch(await readFile(path.join(f.workspaceRoot, '.service-lasso', 'operator-v2', 'config-patch', file), 'utf8'), /PRIVATE_VALUE_2128/);

    const execution = { planId: plan.planId, idempotencyKey: 'config-patch-proof-2128', expectedRevision: plan.expectedRevision,
      confirmationId: plan.confirmation.id, confirmationResponse: plan.confirmation.phraseKey };
    const wrong = await f.request(route + '/execute', { body: { ...execution, confirmationResponse: plan.confirmation.phraseKey + 'x' } });
    assert.notEqual(wrong.status, 200);
    assert.equal(await readFile(manifestPath, 'utf8'), before);
    assert.equal((await f.request(route + '/execute', { body: { ...execution, extra: 'x' } })).status, 400);

    const accepted = await f.request(route + '/execute', { body: execution });
    assert.equal(accepted.status, 200, JSON.stringify(accepted.body));
    assert.equal(accepted.body.data.operation.actionId, 'config_patch');
    const operation = await completed(f, accepted.body.data.operation.operationId);
    assert.equal(operation.status, 'succeeded', JSON.stringify(operation));
    const after = JSON.parse(await readFile(manifestPath, 'utf8'));
    assert.equal(after.autostart, true);
    assert.equal(after.monitoring.intervalSeconds, 45);
    assert.equal(after.env.PRIVATE_SENTINEL, 'PRIVATE_VALUE_2128');
    const backups = (await f.request(route + '/config/backups')).body.data.revisions;
    assert.ok(backups.some(row => /config_patch/.test(row.reason ?? '')));
    const audit = (await f.request('/api/operator/v2/audit?serviceId=' + serviceId + '&status=all')).body.data.rows;
    assert.ok(audit.some(row => row.action === 'service.config.save' && row.status === 'success'));

    const replay = await f.request(route + '/execute', { body: execution });
    assert.equal(replay.status, 200);
    assert.equal(replay.body.data.operation.operationId, accepted.body.data.operation.operationId);
    const reused = await f.request(route + '/execute', { body: { ...execution, idempotencyKey: 'config-patch-proof-2128-b' } });
    assert.notEqual(reused.status, 200, 'a consumed confirmation must not apply twice');
  } finally { await f.close(); }
});

test('config patch execute refuses a configuration that drifted after preview', async () => {
  const f = await fixture();
  try {
    const manifestPath = path.join(f.serviceRoot, 'service.json');
    const form = (await f.request(route + '/config-form')).body.data;
    const plan = (await f.request(route + '/config-preview', { body: { expectedRevision: form.definitionRevision,
      operations: [{ op: 'set', selector: 'autostart', value: true }] } })).body.data;
    const drifted = JSON.parse(await readFile(manifestPath, 'utf8'));
    drifted.description = 'Changed underneath the preview';
    await writeFile(manifestPath, JSON.stringify(drifted, null, 2) + '\n');
    const stale = await f.request(route + '/execute', { body: { planId: plan.planId, idempotencyKey: 'config-patch-drift-2128',
      expectedRevision: plan.expectedRevision, confirmationId: plan.confirmation.id, confirmationResponse: plan.confirmation.phraseKey } });
    assert.equal(stale.status, 409, JSON.stringify(stale.body));
    assert.equal(JSON.parse(await readFile(manifestPath, 'utf8')).autostart, false);
  } finally { await f.close(); }
});

test('declared action runs only through a typed-confirmed preview and reports blocked or payload actions', async () => {
  const f = await fixture();
  try {
    const form = (await f.request(route + '/action-form')).body.data;
    const byId = Object.fromEntries(form.actions.map(action => [action.actionId, action]));
    assert.equal(byId['write-marker'].availability.available, true);
    assert.equal(byId['write-marker'].expectedRevision, form.definitionRevision);
    assert.equal(byId['needs-running'].availability.reasonCode, 'dependency_blocked');
    assert.equal(byId['needs-running'].expectedRevision, null);
    assert.equal(byId['needs-payload'].availability.reasonCode, 'unsupported_capability');
    const observer = (await f.request(route + '/action-form', { headers: viewer })).body.data;
    assert.ok(observer.actions.every(action => action.availability.reasonCode === 'permission_denied'));

    const previewBody = { actionId: 'declared_action_run', definitionRevision: form.definitionRevision,
      expectedRevision: form.definitionRevision, input: { declaredActionId: 'write-marker' } };
    assert.equal((await f.request(route + '/preview', { body: { ...previewBody, input: { declaredActionId: 'write-marker', payload: {} } } })).status, 400);
    assert.equal((await f.request(route + '/preview', { body: { ...previewBody, input: { declaredActionId: 'missing' } } })).status, 404);
    const blocked = await f.request(route + '/preview', { body: { ...previewBody, input: { declaredActionId: 'needs-running' } } });
    assert.equal(blocked.body.error.code, 'dependency_blocked', JSON.stringify(blocked.body));
    const preview = await f.request(route + '/preview', { body: previewBody });
    assert.equal(preview.status, 200, JSON.stringify(preview.body));
    const plan = preview.body.data;
    assert.equal(plan.actionId, 'declared_action_run');
    assert.deepEqual(plan.effects, ['run_declared_action']);
    assert.match(plan.confirmation.phraseKey, /^confirm declared-action-run [a-f0-9]{32}$/);
    await assert.rejects(readFile(path.join(f.serviceRoot, 'action-marker.txt')));

    const execution = { planId: plan.planId, idempotencyKey: 'declared-action-proof-2128', expectedRevision: plan.expectedRevision,
      confirmationId: plan.confirmation.id, confirmationResponse: plan.confirmation.phraseKey };
    assert.notEqual((await f.request(route + '/execute', { body: { ...execution, confirmationResponse: 'confirm declared-action-run wrong' } })).status, 200);
    await assert.rejects(readFile(path.join(f.serviceRoot, 'action-marker.txt')));
    const accepted = await f.request(route + '/execute', { body: execution });
    assert.equal(accepted.status, 200, JSON.stringify(accepted.body));
    const operation = await completed(f, accepted.body.data.operation.operationId);
    assert.equal(operation.actionId, 'declared_action_run');
    assert.equal(operation.status, 'succeeded', JSON.stringify(operation));
    assert.equal(await readFile(path.join(f.serviceRoot, 'action-marker.txt'), 'utf8'), 'ran');
    const audit = (await f.request('/api/operator/v2/audit?serviceId=' + serviceId + '&status=all')).body.data.rows;
    assert.ok(audit.some(row => row.action === 'service.action.run' && row.status === 'success'));
  } finally { await f.close(); }
});

test('inbox and queue review mutations are CAS-bound, audited and advertised only on mutations=cas', async () => {
  const f = await fixture();
  try {
    await upsertOperatorInboxItem(f.workspaceRoot, { dedupeKey: 'review-inbox-2128', title: 'Review', summary: 'Review inbox fixture',
      type: 'service', severity: 'warning', source: 'service', relatedTarget: { serviceId } });
    await upsertOperatorActionItem(f.workspaceRoot, { dedupeKey: 'review-queue-2128', severity: 'warning',
      source: { kind: 'manual', serviceId, reference: null }, title: 'Review', summary: 'Review queue fixture' });
    await upsertOperatorActionItem(f.workspaceRoot, { dedupeKey: 'review-queue-2128-b', severity: 'info',
      source: { kind: 'manual', serviceId, reference: null }, title: 'Defer', summary: 'Defer queue fixture' });

    const plain = (await f.request('/api/operator/v2/discovery?metadata=cas')).body.data;
    assert.equal(plain.capabilities.some(row => row.id === 'inbox_mark_read'), false);
    const negotiated = (await f.request('/api/operator/v2/discovery?metadata=cas&mutations=cas')).body.data;
    for (const id of ['inbox_mark_read', 'inbox_set_visibility', 'queue_acknowledge', 'queue_defer']) {
      const capability = negotiated.capabilities.find(row => row.id === id);
      assert.equal(capability.availability.available, true, id);
      assert.deepEqual(capability.bindingRequirements, ['projection_revision']);
    }
    assert.equal((await f.request('/api/operator/v2/discovery?mutations=yes')).status, 400);

    const inboxQuery = '/api/operator/v2/inbox?filter=all&limit=25&serviceId=' + serviceId;
    const page = (await f.request(inboxQuery)).body.data;
    const row = page.rows[0];
    assert.deepEqual(row.capabilityIds, ['inbox_mark_read', 'inbox_set_visibility']);
    const inboxRoute = '/api/operator/v2/inbox/' + encodeURIComponent(row.rowId);
    assert.equal((await f.request(inboxRoute, { method: 'PATCH', body: { expectedRevision: page.sourceRevision, op: 'mark_read' }, headers: viewer })).status, 403);
    assert.equal((await f.request(inboxRoute, { method: 'PATCH', body: { expectedRevision: page.sourceRevision, op: 'delete' } })).status, 400);
    assert.equal((await f.request(inboxRoute, { method: 'PATCH', body: { expectedRevision: 'projection-' + '0'.repeat(64), op: 'mark_read' } })).status, 409);
    const marked = await f.request(inboxRoute, { method: 'PATCH', body: { expectedRevision: page.sourceRevision, op: 'mark_read' } });
    assert.equal(marked.status, 200, JSON.stringify(marked.body));
    assert.deepEqual(Object.keys(marked.body.data).sort(), ['rowId', 'sourceRevision', 'status', 'visibility']);
    assert.equal(marked.body.data.status, 'read');
    assert.notEqual(marked.body.data.sourceRevision, page.sourceRevision);
    // The same revision cannot be replayed once the page changed.
    assert.equal((await f.request(inboxRoute, { method: 'PATCH', body: { expectedRevision: page.sourceRevision, op: 'mark_read' } })).status, 409);
    const fresh = (await f.request(inboxQuery)).body.data;
    assert.equal(fresh.sourceRevision, marked.body.data.sourceRevision);
    const hidden = await f.request(inboxRoute, { method: 'PATCH', body: { expectedRevision: fresh.sourceRevision, op: 'set_visibility', visibility: 'hidden' } });
    assert.equal(hidden.status, 200, JSON.stringify(hidden.body));
    assert.equal(hidden.body.data.visibility, 'hidden');

    const queueQuery = '/api/operator/v2/queue?limit=25&status=all&serviceId=' + serviceId;
    const queue = (await f.request(queueQuery)).body.data;
    const ackRow = queue.rows.find(entry => entry.summary === 'Review queue fixture');
    const deferRow = queue.rows.find(entry => entry.summary === 'Defer queue fixture');
    const ack = await f.request('/api/operator/v2/queue/' + encodeURIComponent(ackRow.rowId) + '/acknowledge', { body: { expectedRevision: queue.sourceRevision } });
    assert.equal(ack.status, 200, JSON.stringify(ack.body));
    assert.equal(ack.body.data.status, 'acknowledged');
    const stale = await f.request('/api/operator/v2/queue/' + encodeURIComponent(deferRow.rowId) + '/defer',
      { body: { expectedRevision: queue.sourceRevision, deferredUntil: new Date(Date.now() + 3_600_000).toISOString() } });
    assert.equal(stale.status, 409);
    const queue2 = (await f.request(queueQuery)).body.data;
    assert.equal((await f.request('/api/operator/v2/queue/' + encodeURIComponent(deferRow.rowId) + '/defer',
      { body: { expectedRevision: queue2.sourceRevision, deferredUntil: '2000-01-01T00:00:00.000Z' } })).status, 422);
    const deferred = await f.request('/api/operator/v2/queue/' + encodeURIComponent(deferRow.rowId) + '/defer',
      { body: { expectedRevision: queue2.sourceRevision, deferredUntil: new Date(Date.now() + 3_600_000).toISOString() } });
    assert.equal(deferred.status, 200, JSON.stringify(deferred.body));
    assert.equal(deferred.body.data.status, 'deferred');
    const queue3 = (await f.request(queueQuery)).body.data;
    assert.equal((await f.request('/api/operator/v2/queue/missing/acknowledge', { body: { expectedRevision: queue3.sourceRevision } })).status, 404);

    const audit = (await f.request('/api/operator/v2/audit?status=all')).body.data.rows.map(entry => entry.action);
    for (const action of ['operator.inbox.mark_read', 'operator.inbox.set_visibility', 'operator.action.acknowledge', 'operator.action.defer']) {
      assert.ok(audit.includes(action), action);
    }
  } finally { await f.close(); }
});
