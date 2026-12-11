import test from 'node:test';
import assert from 'node:assert/strict';
import { rm } from 'node:fs/promises';
import path from 'node:path';
import { getLifecycleState, resetLifecycleState } from '../dist/runtime/lifecycle/store.js';
import { readOperatorActionQueue, upsertOperatorActionItem } from '../dist/runtime/operator/action-queue.js';
import { startApiServer } from '../dist/server/index.js';
import { queueRowPlanId, queueRowRemediation } from '../dist/server/operator-v2-queue-plan-id.js';
import { makeTempServicesRoot, writeExecutableFixtureService } from './test-helpers.js';

// #2133: queue rows carry plans; queue_plan_execute is CAS-bound, typed-confirmed and audited.
const serviceId = 'queue-plan-fixture';
const remote = { 'x-service-lasso-internal-proxy': 'serviceadmin', 'x-service-lasso-proxy': 'serviceadmin',
  'x-service-lasso-trusted-ingress': 'serviceadmin-loopback', 'x-service-lasso-client-address': '192.0.2.1' };
const viewer = { ...remote, 'x-service-lasso-zitadel-user-id': 'queue-viewer', 'x-service-lasso-zitadel-roles': 'viewer' };

function isolateRegistries(root) {
  const old = {};
  for (const [key, name] of [['SERVICE_LASSO_INSTANCE_REGISTRY_PATH', 'instances.json'], ['SERVICE_LASSO_HOST_PORT_REGISTRY_PATH', 'ports.json']]) {
    old[key] = process.env[key]; process.env[key] = path.join(root, name);
  }
  return () => { for (const [key, value] of Object.entries(old)) { if (value === undefined) delete process.env[key]; else process.env[key] = value; } };
}

async function fixture() {
  resetLifecycleState();
  const root = await makeTempServicesRoot('operator-v2-queue-plan-');
  const restore = isolateRegistries(root.tempRoot);
  await writeExecutableFixtureService(root.servicesRoot, serviceId, { autostart: false });
  const runtime = await startApiServer({ port: 0, ...root, runtimeGenerationId: 'queue-plan-generation', autostart: false, monitor: false, updateScheduler: false });
  const request = async (suffix, options = {}) => {
    const { method = options.body === undefined ? 'GET' : 'POST', body, headers = {} } = options;
    const response = await fetch(runtime.url + suffix, { method,
      headers: { ...(body === undefined ? {} : { 'content-type': 'application/json' }), ...headers },
      ...(body === undefined ? {} : { body: JSON.stringify(body) }) });
    const text = await response.text();
    let parsed; try { parsed = JSON.parse(text); } catch { parsed = text; }
    return { status: response.status, body: parsed, text };
  };
  const close = async () => { await runtime.stop(); restore(); resetLifecycleState(); await rm(root.tempRoot, { recursive: true, force: true }); };
  return { ...root, request, close };
}

async function completed(f, operationId) {
  for (let attempt = 0; attempt < 250; attempt += 1) {
    const result = await f.request('/api/operator/v2/operations/' + operationId);
    assert.equal(result.status, 200, JSON.stringify(result.body));
    if (result.body.data.operation.outcome !== null) return result.body.data.operation;
    await new Promise(resolve => setTimeout(resolve, 20));
  }
  assert.fail('operation did not settle');
}

test('queue row plans follow a closed remediation mapping and only apply to open service rows', () => {
  const base = { id: 'action-x', dedupeKey: 'x', status: 'open', updatedAt: '2026-12-11T00:00:00.000Z', source: { kind: 'config_drift', serviceId, reference: null } };
  assert.equal(queueRowRemediation(base), 'service_configure');
  assert.equal(queueRowRemediation({ ...base, source: { ...base.source, kind: 'update' } }), 'update_check');
  assert.equal(queueRowRemediation({ ...base, source: { ...base.source, kind: 'blocked_start' } }), 'service_start');
  assert.equal(queueRowRemediation({ ...base, source: { ...base.source, kind: 'failed_check' } }), 'service_restart');
  assert.equal(queueRowRemediation({ ...base, source: { ...base.source, kind: 'recovery' } }), 'service_restart');
  for (const kind of ['manual', 'diagnostic']) assert.equal(queueRowRemediation({ ...base, source: { ...base.source, kind } }), null);
  assert.equal(queueRowRemediation({ ...base, status: 'deferred' }), null);
  assert.equal(queueRowRemediation({ ...base, status: 'acknowledged' }), null);
  assert.equal(queueRowRemediation({ ...base, source: { ...base.source, serviceId: null } }), null);
  assert.equal(queueRowRemediation({ ...base, source: { ...base.source, serviceId: '@runtime' } }), null);
  assert.match(queueRowPlanId(base), /^queue-plan-service-configure-[a-f0-9]{32}$/);
  assert.equal(queueRowPlanId(base), queueRowPlanId({ ...base }));
  assert.notEqual(queueRowPlanId(base), queueRowPlanId({ ...base, updatedAt: '2026-12-11T00:00:01.000Z' }));
});

test('queue plan execute is CAS-bound, typed-confirmed, acknowledges on success, audits and replays', async () => {
  const f = await fixture();
  try {
    await upsertOperatorActionItem(f.workspaceRoot, { dedupeKey: 'queue-plan-2133-drift', severity: 'warning',
      source: { kind: 'blocked_start', serviceId, reference: null }, title: 'Blocked', summary: 'Blocked start fixture' });
    await upsertOperatorActionItem(f.workspaceRoot, { dedupeKey: 'queue-plan-2133-manual', severity: 'info',
      source: { kind: 'manual', serviceId, reference: null }, title: 'Manual', summary: 'Manual fixture' });
    await upsertOperatorActionItem(f.workspaceRoot, { dedupeKey: 'queue-plan-2133-runtime', severity: 'info',
      source: { kind: 'config_drift', serviceId: null, reference: null }, title: 'Runtime', summary: 'Runtime fixture' });

    const plain = (await f.request('/api/operator/v2/discovery?metadata=cas')).body.data;
    assert.equal(plain.capabilities.some(row => row.id === 'queue_plan_execute'), false);
    const casOnly = (await f.request('/api/operator/v2/discovery?metadata=cas&mutations=cas')).body.data;
    assert.equal(casOnly.capabilities.some(row => row.id === 'queue_plan_execute'), false);
    assert.equal((await f.request('/api/operator/v2/discovery?plans=queue')).status, 400);
    assert.equal((await f.request('/api/operator/v2/discovery?mutations=cas&plans=all')).status, 400);
    const negotiated = (await f.request('/api/operator/v2/discovery?metadata=cas&mutations=cas&plans=queue')).body.data;
    const capability = negotiated.capabilities.find(row => row.id === 'queue_plan_execute');
    assert.equal(capability.availability.available, true);
    assert.equal(capability.confirmationPolicy, 'required');
    assert.deepEqual(capability.bindingRequirements, ['projection_revision']);
    const observer = (await f.request('/api/operator/v2/discovery?metadata=cas&mutations=cas&plans=queue', { headers: viewer })).body.data;
    assert.equal(observer.capabilities.find(row => row.id === 'queue_plan_execute').availability.reasonCode, 'permission_denied');

    const all = (await f.request('/api/operator/v2/queue?limit=25&status=open')).body.data;
    assert.equal(all.rows.find(row => row.summary === 'Runtime fixture').planId, null);
    const queueQuery = '/api/operator/v2/queue?limit=25&status=open&serviceId=' + serviceId;
    const page = (await f.request(queueQuery)).body.data;
    const drift = page.rows.find(row => row.summary === 'Blocked start fixture');
    const manual = page.rows.find(row => row.summary === 'Manual fixture');
    assert.match(drift.planId, /^queue-plan-service-start-[a-f0-9]{32}$/);
    assert.equal(manual.planId, null);

    const previewRoute = '/api/operator/v2/queue/' + encodeURIComponent(drift.rowId) + '/preview';
    assert.equal((await f.request(previewRoute, { body: { expectedRevision: page.sourceRevision }, headers: viewer })).status, 403);
    assert.equal((await f.request(previewRoute, { body: { expectedRevision: page.sourceRevision, extra: true } })).status, 400);
    { const r = await f.request(previewRoute, { body: { expectedRevision: 'projection-' + '0'.repeat(64) } }); assert.equal(r.status, 409, JSON.stringify(r.body)); }
    const noPlan = await f.request('/api/operator/v2/queue/' + encodeURIComponent(manual.rowId) + '/preview', { body: { expectedRevision: page.sourceRevision } });
    assert.equal(noPlan.status, 422, JSON.stringify(noPlan.body));
    assert.equal(noPlan.body.error.code, 'unsupported_capability');

    const preview = await f.request(previewRoute, { body: { expectedRevision: page.sourceRevision } });
    assert.equal(preview.status, 200, JSON.stringify(preview.body));
    const plan = preview.body.data;
    assert.equal(plan.actionId, 'queue_plan_execute');
    assert.equal(plan.serviceId, serviceId);
    assert.equal(plan.expectedRevision, page.sourceRevision);
    assert.deepEqual(plan.targets, [serviceId]);
    assert.deepEqual(plan.effects, ['start_runtime', 'acknowledge_queue']);
    assert.equal(plan.confirmation.required, true);
    assert.match(plan.confirmation.phraseKey, /^confirm queue-plan-execute [a-f0-9]{32}$/);
    assert.ok(Date.parse(plan.confirmation.expiresAt) <= Date.parse(plan.expiresAt));
    const detail = (await f.request('/api/operator/v2/services/' + serviceId)).body.data;
    assert.equal(plan.definitionRevision, detail.summary.definitionRevision);
    assert.equal(plan.generation, detail.summary.generation);
    assert.equal(plan.modelEpoch, detail.summary.modelEpoch);

    const executeRoute = '/api/operator/v2/services/' + serviceId + '/execute';
    const execution = { planId: plan.planId, idempotencyKey: 'queue-plan-proof-2133', expectedRevision: plan.expectedRevision,
      confirmationId: plan.confirmation.id, confirmationResponse: plan.confirmation.phraseKey };
    assert.notEqual((await f.request(executeRoute, { body: { ...execution, confirmationResponse: 'confirm queue-plan-execute ' + '0'.repeat(32) } })).status, 200);
    assert.equal((await f.request(executeRoute, { body: { ...execution, extra: 1 } })).status, 400);
    assert.equal((await readOperatorActionQueue(f.workspaceRoot)).items.find(item => item.id === drift.rowId).status, 'open');
    assert.equal(getLifecycleState(serviceId).running, false);

    const accepted = await f.request(executeRoute, { body: execution });
    assert.equal(accepted.status, 200, JSON.stringify(accepted.body));
    const operation = await completed(f, accepted.body.data.operation.operationId);
    assert.equal(operation.actionId, 'queue_plan_execute');
    assert.equal(operation.status, 'succeeded', JSON.stringify(operation));
    assert.equal((await readOperatorActionQueue(f.workspaceRoot)).items.find(item => item.id === drift.rowId).status, 'acknowledged');
    assert.equal(getLifecycleState(serviceId).running, true);
    const replay = await f.request(executeRoute, { body: execution });
    assert.equal(replay.status, 200, JSON.stringify(replay.body));
    assert.equal(replay.body.data.operation.operationId, accepted.body.data.operation.operationId);

    const after = (await f.request(queueQuery)).body.data;
    assert.equal(after.rows.some(row => row.rowId === drift.rowId), false);
    const audit = (await f.request('/api/operator/v2/audit?status=all&serviceId=' + serviceId)).body.data.rows;
    assert.ok(audit.some(row => row.action === 'operator.action.plan_execute' && row.status === 'success'), JSON.stringify(audit.map(row => row.action)));
  } finally { await f.close(); }
});

test('queue plan execute refuses a queue that changed after preview', async () => {
  const f = await fixture();
  try {
    await upsertOperatorActionItem(f.workspaceRoot, { dedupeKey: 'queue-plan-2133-stale', severity: 'warning',
      source: { kind: 'blocked_start', serviceId, reference: null }, title: 'Blocked', summary: 'Stale fixture' });
    const page = (await f.request('/api/operator/v2/queue?limit=25&status=open&serviceId=' + serviceId)).body.data;
    const row = page.rows[0];
    const previewed = await f.request('/api/operator/v2/queue/' + encodeURIComponent(row.rowId) + '/preview', { body: { expectedRevision: page.sourceRevision } });
    assert.equal(previewed.status, 200, JSON.stringify(previewed.body));
    const plan = previewed.body.data;
    await upsertOperatorActionItem(f.workspaceRoot, { dedupeKey: 'queue-plan-2133-other', severity: 'info',
      source: { kind: 'manual', serviceId, reference: null }, title: 'Other', summary: 'Another row' });
    const result = await f.request('/api/operator/v2/services/' + serviceId + '/execute', { body: { planId: plan.planId, idempotencyKey: 'queue-plan-stale-2133',
      expectedRevision: plan.expectedRevision, confirmationId: plan.confirmation.id, confirmationResponse: plan.confirmation.phraseKey } });
    assert.equal(result.status, 409, JSON.stringify(result.body));
    assert.equal((await readOperatorActionQueue(f.workspaceRoot)).items.find(item => item.id === row.rowId).status, 'open');
  } finally { await f.close(); }
});
