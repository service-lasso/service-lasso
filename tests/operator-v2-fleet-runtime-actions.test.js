import test from 'node:test';
import assert from 'node:assert/strict';
import { rm } from 'node:fs/promises';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { startApiServer } from '../dist/server/index.js';
import { getLifecycleState, resetLifecycleState } from '../dist/runtime/lifecycle/store.js';
import { readAuditEvents } from '../dist/runtime/audit/store.js';
import { operatorV2FleetBody } from '../dist/server/operator-v2-fleet.js';
import { makeTempServicesRoot, writeExecutableFixtureService } from './test-helpers.js';

const remoteViewer = { 'x-service-lasso-internal-proxy': 'serviceadmin', 'x-service-lasso-proxy': 'serviceadmin',
  'x-service-lasso-trusted-ingress': 'serviceadmin-loopback', 'x-service-lasso-client-address': '192.0.2.1',
  'x-service-lasso-zitadel-user-id': 'fleet-viewer', 'x-service-lasso-zitadel-roles': 'viewer' };

function isolateRegistries(root) {
  const old = {};
  for (const [key, name] of [['SERVICE_LASSO_INSTANCE_REGISTRY_PATH', 'instances.json'], ['SERVICE_LASSO_HOST_PORT_REGISTRY_PATH', 'ports.json']]) {
    old[key] = process.env[key]; process.env[key] = path.join(root, name);
  }
  return () => { for (const [key, value] of Object.entries(old)) { if (value === undefined) delete process.env[key]; else process.env[key] = value; } };
}

async function call(runtime, suffix, body, headers = {}) {
  const response = await fetch(`${runtime.url}/api/operator/v2/${suffix}`, {
    ...(body === undefined ? {} : { method: 'POST', body: JSON.stringify(body) }), headers: { 'content-type': 'application/json', ...headers },
  });
  const text = await response.text();
  const envelope = JSON.parse(text);
  assert.equal(envelope.contractVersion, 'service-lasso-operator.v2', text);
  return { status: response.status, data: envelope.data, error: envelope.error };
}
async function getJson(url, headers = {}) {
  const response = await fetch(url, { headers });
  return { status: response.status, body: await response.json() };
}
async function accepted(runtime, suffix, body, headers) {
  const result = await call(runtime, suffix, body, headers);
  assert.equal(result.status, 200, JSON.stringify(result)); return result.data;
}
async function waitOperation(runtime, id, headers) {
  for (let count = 0; count < 150; count++) {
    const { operation } = await accepted(runtime, `operations/${id}`, undefined, headers);
    if (['succeeded', 'failed', 'skipped', 'cancelled', 'unknown_after_crash'].includes(operation.status)) return operation;
    await delay(100);
  }
  assert.fail('durable fleet operation did not reach a terminal state');
}
function execution(preview, idempotencyKey) {
  return { actionId: preview.actionId, planId: preview.planId, expectedRevision: preview.expectedRevision, idempotencyKey,
    confirmationId: preview.confirmation.id, confirmationResponse: preview.confirmation.phraseKey };
}

test('#2120 runtime action bodies close the preview/execute input surface', () => {
  assert.deepEqual(operatorV2FleetBody({ actionId: 'runtime_start_all', expectedRevision: 'runtime-1' }, false),
    { actionId: 'runtime_start_all', expectedRevision: 'runtime-1' });
  assert.deepEqual(operatorV2FleetBody({ actionId: 'runtime_set_autostart', expectedRevision: 'runtime-1', autostart: false }, false),
    { actionId: 'runtime_set_autostart', expectedRevision: 'runtime-1', autostart: false });
  for (const body of [
    { actionId: 'runtime_set_autostart', expectedRevision: 'runtime-1' },
    { actionId: 'runtime_set_autostart', expectedRevision: 'runtime-1', autostart: 'false' },
    { actionId: 'runtime_set_autostart', expectedRevision: 'runtime-1', autostart: false, extra: true },
    { actionId: 'runtime_reload', expectedRevision: 'runtime-1', autostart: false },
    { actionId: 'runtime_reload', expectedRevision: 'runtime-1', extra: true },
  ]) assert.throws(() => operatorV2FleetBody(body, false), /invalid/);
  const execute = { actionId: 'runtime_set_autostart', planId: 'plan', expectedRevision: 'runtime-1',
    idempotencyKey: 'idempotency-key', confirmationId: 'confirmation', confirmationResponse: 'phrase' };
  assert.deepEqual(operatorV2FleetBody(execute, true), execute);
  assert.throws(() => operatorV2FleetBody({ ...execute, autostart: true }, true), /invalid/);
  assert.throws(() => operatorV2FleetBody({ ...execute, extra: true }, true), /invalid/);
});

test('#2120 extended runtime availability and confirmed reload work end to end', async () => {
  resetLifecycleState();
  const { tempRoot, servicesRoot, workspaceRoot } = await makeTempServicesRoot('v2-runtime-reload-');
  const restore = isolateRegistries(tempRoot);
  let runtime;
  try {
    await writeExecutableFixtureService(servicesRoot, 'reload-fixture', { autostart: false });
    runtime = await startApiServer({ port: 0, servicesRoot, workspaceRoot, runtimeGenerationId: 'runtime-reload-generation', autostart: false });

    const defaultAvailability = await accepted(runtime, 'runtime/availability');
    assert.deepEqual(defaultAvailability.capabilities.map(row => row.id), ['runtime_start_all', 'runtime_stop_all']);
    assert.equal('startup' in defaultAvailability, false);
    assert.equal((await call(runtime, 'runtime/availability?actions=other')).status, 400);
    assert.equal((await call(runtime, 'runtime/availability?actions=extended&extra=1')).status, 400);

    const extendedAvailability = await accepted(runtime, 'runtime/availability?actions=extended');
    assert.deepEqual(extendedAvailability.capabilities.map(row => row.id),
      ['runtime_start_all', 'runtime_stop_all', 'runtime_reload', 'runtime_set_autostart']);
    assert.deepEqual(extendedAvailability.startup, { autostart: true });
    assert.equal(extendedAvailability.capabilities.find(row => row.id === 'runtime_reload').availability.available, true);
    const reloadCapability = extendedAvailability.capabilities.find(row => row.id === 'runtime_reload');
    assert.equal(reloadCapability.requiredProfile, 'operator');
    assert.deepEqual(reloadCapability.requiredScopes, ['service-lasso:read', 'service-lasso:lifecycle:write']);

    const startPreview = await accepted(runtime, 'runtime/preview', { actionId: 'runtime_start_all', expectedRevision: extendedAvailability.runtimeRevision });
    const start = await accepted(runtime, 'runtime/execute', execution(startPreview, 'runtime-reload-start'));
    assert.equal((await waitOperation(runtime, start.operation.operationId)).status, 'succeeded');
    assert.equal(getLifecycleState('reload-fixture').running, true);
    const reloadAvailability = await accepted(runtime, 'runtime/availability?actions=extended');

    assert.equal((await call(runtime, 'runtime/preview', { actionId: 'runtime_reload', expectedRevision: 'runtime-stale' })).status, 409);
    assert.equal((await call(runtime, 'runtime/preview', { actionId: 'runtime_reload', expectedRevision: reloadAvailability.runtimeRevision, extra: true })).status, 400);
    const wrongPreview = await accepted(runtime, 'runtime/preview', { actionId: 'runtime_reload', expectedRevision: reloadAvailability.runtimeRevision });
    assert.equal((await call(runtime, 'runtime/execute', { ...execution(wrongPreview, 'runtime-reload-wrong'), confirmationResponse: 'confirm runtime-reload wrong' })).status, 409);
    assert.equal((await call(runtime, 'runtime/preview', { actionId: 'runtime_reload', expectedRevision: reloadAvailability.runtimeRevision }, remoteViewer)).status, 403);

    const preview = await accepted(runtime, 'runtime/preview', { actionId: 'runtime_reload', expectedRevision: reloadAvailability.runtimeRevision });
    assert.equal(preview.actionId, 'runtime_reload');
    assert.deepEqual(preview.effects, ['reload_runtime']);
    assert.deepEqual(preview.targets, ['reload-fixture']);
    assert.equal(preview.confirmation.required, true);
    const reload = await accepted(runtime, 'runtime/execute', execution(preview, 'runtime-reload-run'));
    const readback = await waitOperation(runtime, reload.operation.operationId);
    assert.equal(readback.status, 'succeeded');
    assert.equal(readback.scope, 'runtime');
    assert.equal(readback.actionId, 'runtime_reload');
    assert.deepEqual(readback.targets, ['reload-fixture']);
    assert.equal(getLifecycleState('reload-fixture').running, true);

    const audit = await readAuditEvents({ workspaceRoot });
    assert.ok(audit.events.some(row => row.action === 'runtime.reload' && row.outcome === 'success'));
  } finally {
    await runtime?.stop(); restore(); resetLifecycleState(); await rm(tempRoot, { recursive: true, force: true });
  }
});

test('#2120 confirmed autostart toggles the persisted startup setting only from the bound preview', async () => {
  resetLifecycleState();
  const { tempRoot, servicesRoot, workspaceRoot } = await makeTempServicesRoot('v2-runtime-autostart-');
  const restore = isolateRegistries(tempRoot);
  let runtime;
  try {
    runtime = await startApiServer({ port: 0, servicesRoot, workspaceRoot, runtimeGenerationId: 'runtime-autostart-generation', autostart: false });
    const availability = await accepted(runtime, 'runtime/availability?actions=extended');
    assert.deepEqual(availability.startup, { autostart: true });
    const capability = availability.capabilities.find(row => row.id === 'runtime_set_autostart');
    assert.equal(capability.availability.available, true);
    assert.equal(capability.requiredProfile, 'maintainer');
    assert.deepEqual(capability.requiredScopes, ['service-lasso:read', 'service-lasso:config:write']);

    assert.equal((await call(runtime, 'runtime/preview', { actionId: 'runtime_set_autostart', expectedRevision: availability.runtimeRevision })).status, 400);
    assert.equal((await call(runtime, 'runtime/preview', { actionId: 'runtime_set_autostart', expectedRevision: availability.runtimeRevision, autostart: 'true' })).status, 400);
    assert.equal((await call(runtime, 'runtime/preview', { actionId: 'runtime_set_autostart', expectedRevision: availability.runtimeRevision, autostart: true, extra: true })).status, 400);
    assert.equal((await call(runtime, 'runtime/preview', { actionId: 'runtime_set_autostart', expectedRevision: 'runtime-stale', autostart: true })).status, 409);
    assert.equal((await call(runtime, 'runtime/preview', { actionId: 'runtime_set_autostart', expectedRevision: availability.runtimeRevision, autostart: true }, remoteViewer)).status, 403);

    const wrongPreview = await accepted(runtime, 'runtime/preview', { actionId: 'runtime_set_autostart', expectedRevision: availability.runtimeRevision, autostart: true });
    assert.equal((await call(runtime, 'runtime/execute', { ...execution(wrongPreview, 'runtime-autostart-wrong'), confirmationResponse: 'confirm runtime-set-autostart wrong' })).status, 409);

    const enablePreview = await accepted(runtime, 'runtime/preview', { actionId: 'runtime_set_autostart', expectedRevision: availability.runtimeRevision, autostart: true });
    assert.deepEqual(enablePreview.effects, ['enable_autostart']);
    assert.deepEqual(enablePreview.targets, []);
    assert.equal(enablePreview.actionId, 'runtime_set_autostart');
    assert.equal((await call(runtime, 'runtime/execute', { ...execution(enablePreview, 'runtime-autostart-enable'), autostart: false })).status, 400);
    const enabled = await accepted(runtime, 'runtime/execute', execution(enablePreview, 'runtime-autostart-enable'));
    const enabledReadback = await waitOperation(runtime, enabled.operation.operationId);
    assert.equal(enabledReadback.status, 'succeeded');
    assert.equal(enabledReadback.actionId, 'runtime_set_autostart');
    assert.deepEqual(enabledReadback.targets, []);
    assert.equal((await getJson(`${runtime.url}/api/runtime/settings/startup`)).body.startup.autostart, true);

    const disablePreview = await accepted(runtime, 'runtime/preview', { actionId: 'runtime_set_autostart', expectedRevision: availability.runtimeRevision, autostart: false });
    assert.deepEqual(disablePreview.effects, ['disable_autostart']);
    const disabled = await accepted(runtime, 'runtime/execute', execution(disablePreview, 'runtime-autostart-disable'));
    assert.equal((await waitOperation(runtime, disabled.operation.operationId)).status, 'succeeded');
    const persisted = await getJson(`${runtime.url}/api/runtime/settings/startup`);
    assert.equal(persisted.body.startup.autostart, false);
    assert.deepEqual((await accepted(runtime, 'runtime/availability?actions=extended')).startup, { autostart: false });

    const audit = await readAuditEvents({ workspaceRoot });
    assert.ok(audit.events.some(row => row.action === 'runtime.startup-settings.updated' && row.outcome === 'success'));
  } finally {
    await runtime?.stop(); restore(); resetLifecycleState(); await rm(tempRoot, { recursive: true, force: true });
  }
});
