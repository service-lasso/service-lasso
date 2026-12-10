import test from 'node:test';
import assert from 'node:assert/strict';

import {
  OPERATOR_V2_CONTRACT,
  buildOperatorV2Detail,
  buildOperatorV2Discovery,
  buildOperatorV2Cancel,
  buildOperatorV2LifecycleAvailability,
  buildOperatorV2LifecycleAvailabilityFromActions,
  buildOperatorV2LifecycleAvailabilityReady,
  buildOperatorV2Preview,
  operatorV2ActionFromPhrase,
  operatorV2ActionToGuarded,
  operatorV2Effects,
  buildOperatorV2Operation,
  buildOperatorV2Readback,
  buildOperatorV2ServicesPage,
  operatorV2Envelope,
} from '../dist/server/operator-v2.js';

test('v2 envelope is closed and UTC-formatted', () => {
  const value = operatorV2Envelope({ ok: true }, 'request-1', new Date('2026-11-20T12:00:00.000Z'));
  assert.deepEqual(value, {
    contractVersion: OPERATOR_V2_CONTRACT,
    requestId: 'request-1',
    generatedAt: '2026-11-20T12:00:00.000Z',
    data: { ok: true },
  });
});

test('v2 discovery has bounded read capabilities and no mutations', () => {
  const discovery = buildOperatorV2Discovery();
  assert.equal(discovery.mutationSemantics, 'unavailable');
  assert.deepEqual(discovery.limits, {
    requestBytes: 65536,
    responseBytes: 262144,
    errorBytes: 8192,
    depth: 16,
    totalValues: 8192,
    propertyNameBytes: 128,
    publicStringBytes: 4096,
    idBytes: 128,
    summaryBytes: 512,
    displayNameBytes: 256,
    descriptionBytes: 1024,
    pageRows: 100,
    contextBytes: 4096,
  });
  assert.deepEqual(discovery.capabilities.map((entry) => entry.id), [
    'read_overview',
    'read_detail',
    'read_graph',
    'read_variables',
    'read_endpoints',
    'read_health_history',
    'read_inbox',
    'read_queue',
    'read_audit',
    'read_logs',
    'service_meta_read',
  ]);
  assert.ok(discovery.capabilities.every((entry) => entry.confirmationPolicy === 'none'));
  assert.ok(discovery.capabilities.every((entry) => entry.availability.available === true));
});

test('v2 service page and detail are stable read-only projections', () => {
  const page = buildOperatorV2ServicesPage(
    [
      { id: 'root', name: 'Root', description: 'root service', running: true },
      { id: 'echo', name: 'Echo', running: false },
    ],
    { expiresAt: new Date('2026-11-20T12:01:00.000Z') },
  );
  assert.equal(page.expiresAt, '2026-11-20T12:01:00.000Z');
  assert.equal(page.rows.length, 2);
  assert.equal(page.rows[0].serviceId, 'root');
  assert.equal(page.rows[0].running, 'yes');
  assert.equal(page.rows[1].running, 'no');
  assert.equal(page.rows[0].healthStatus, 'unknown');
  assert.equal(page.rows[0].inboxUnread, null);
  assert.equal(page.rows[0].queuePending, null);
  const detail = buildOperatorV2Detail({
    id: 'root', name: 'Root', running: true, installed: false, configured: true,
    healthStatus: 'unhealthy', providerRole: 'provider',
    dependencies: [{ fromServiceId: 'db', toServiceId: 'root', kind: 'service', state: 'unknown' }],
    endpoints: [{ label: 'http', protocol: 'tcp', port: 8080, availability: { supported: true, available: true, reasonCode: null } }],
    setupMetadata: [{ stepId: 'step-1', description: 'step', rerun: 'manual', definitionRevision: 'revision-real', inputFields: [], status: null, availability: { supported: true, available: true, reasonCode: null }, expectedRevision: 'revision-real' }],
    actionMetadata: [{ actionId: 'action-1', description: 'action', definitionRevision: 'revision-real', payloadPolicy: { inline: false, references: false, allowMixed: false, required: false }, inputFields: null, payloadReferences: [], requiredProfile: 'operator', requiredScopes: [], declaredPermission: 'service:read', availability: { supported: true, available: true, reasonCode: null }, expectedRevision: 'revision-real' }],
  });
  assert.equal(detail.summary.serviceId, 'root');
  assert.equal(detail.summary.installed, 'no');
  assert.equal(detail.summary.configured, 'yes');
  assert.equal(detail.summary.healthStatus, 'unhealthy');
  assert.equal(detail.provider.role, 'provider');
  assert.deepEqual(detail.dependencies, [{ fromServiceId: 'db', toServiceId: 'root', kind: 'service', state: 'unknown' }]);
  assert.deepEqual(detail.endpoints, [{ label: 'http', protocol: 'tcp', port: 8080, availability: { supported: true, available: true, reasonCode: null } }]);
  assert.equal(detail.setupMetadata.length, 1);
  assert.equal(detail.actionMetadata.length, 1);
});

test('v2 lifecycle availability fails closed as unsupported', () => {
  const value = buildOperatorV2LifecycleAvailability('root');
  assert.equal(value.serviceId, 'root');
  assert.equal(value.definitionRevision, null);
  assert.equal(value.generation, null);
  assert.equal(value.modelEpoch, null);
  assert.deepEqual(value.capabilities, []);
  assert.deepEqual(value.mutationBindings, []);
  assert.deepEqual(value.availability, {
    supported: false,
    available: false,
    reasonCode: 'unsupported_capability',
  });
});


test('v2 operation readback maps the durable v1 operation', () => {
  const operation = buildOperatorV2Operation({
    operationId: 'mcp-operation-12345678-1234-1234-1234-123456789abc',
    action: 'service_start',
    targetIds: ['root'],
    status: 'running',
    phase: 'executing',
    outcome: null,
    correlationId: 'mcp-operation-correlation-12345678-1234-1234-1234-123456789abc',
    createdAt: '2026-11-20T12:00:00.000Z',
    updatedAt: '2026-11-20T12:00:01.000Z',
    expiresAt: '2026-11-21T12:00:00.000Z',
    cancellationSupported: false,
  });
  assert.equal(operation.serviceId, 'root');
  assert.equal(operation.actionId, 'service_start');
  assert.deepEqual(buildOperatorV2Readback(operation), { operation });
});


test('v2 ready lifecycle availability has eight capabilities and bindings', () => {
  const value = buildOperatorV2LifecycleAvailabilityReady('root');
  assert.equal(value.availability.available, true);
  assert.equal(value.definitionRevision, 'definition-1');
  assert.equal(value.capabilities.length, 8);
  assert.equal(value.mutationBindings.length, 8);
  assert.deepEqual(value.capabilities.map((entry) => entry.id), [
    'service_install',
    'service_configure',
    'service_start',
    'service_stop',
    'service_restart',
    'update_check',
    'update_download',
    'service_reload',
  ]);
  assert.equal(value.capabilities[0].availability.available, true);
  assert.equal(value.capabilities.at(-1).availability.supported, false);
  assert.deepEqual(value.capabilities.at(-1).availability, {
    supported: false,
    available: false,
    reasonCode: 'unsupported_capability',
  });
  assert.equal(value.mutationBindings[0].expectedRevision, 'definition-1');
  assert.equal(value.mutationBindings.at(-1).expectedRevision, null);
});

test('v2 preview and action mapping bind the guarded action', () => {
  const preview = buildOperatorV2Preview({
    serviceId: 'root',
    actionId: 'service_start',
    definitionRevision: 'definition-1',
    expectedRevision: 'definition-1',
    generation: 'generation-1',
    modelEpoch: 'operator-v2-epoch-1',
    planId: 'plan-1',
    targets: ['root'],
    effects: ['start_runtime'],
    confirmationId: 'confirmation-1',
    confirmationPhrase: 'confirm service-start 0123456789abcdef0123456789abcdef',
    confirmationExpiresAt: '2026-11-20T12:01:00.000Z',
    expiresAt: '2026-11-20T12:01:00.000Z',
  });
  assert.equal(preview.actionId, 'service_start');
  assert.equal(preview.confirmation.required, true);
  assert.equal(operatorV2ActionToGuarded('service_start'), 'service_start');
  assert.equal(operatorV2ActionToGuarded('service_reload'), 'service_reload');
  assert.deepEqual(operatorV2Effects('service_start', ['start operator-v2-fixture']), ['start_runtime']);
  assert.deepEqual(operatorV2Effects('service_reload', ['reload operator-v2-fixture']), ['reload_runtime']);
  assert.deepEqual(operatorV2Effects('service_install', ['install fixture']), ['install_runtime', 'materialize_config']);
  assert.equal(operatorV2ActionFromPhrase(preview.confirmation.phraseKey), 'service_start');
  assert.equal(operatorV2ActionFromPhrase('confirm service-reload 0123456789abcdef0123456789abcdef'), 'service_reload');
  assert.equal(operatorV2ActionFromPhrase('confirm unknown 0123'), null);
});


test('v2 cancellation maps the durable cancellation status', () => {
  const operation = buildOperatorV2Operation({
    operationId: 'mcp-operation-12345678-1234-1234-1234-123456789abc',
    action: 'service_start',
    targetIds: ['root'],
    status: 'cancelling',
    phase: 'cancellation_requested',
    outcome: null,
    correlationId: 'mcp-operation-correlation-12345678-1234-1234-1234-123456789abc',
    createdAt: '2026-11-20T12:00:00.000Z',
    updatedAt: '2026-11-20T12:00:01.000Z',
    expiresAt: '2026-11-21T12:00:00.000Z',
    cancellationSupported: true,
  });
  assert.deepEqual(buildOperatorV2Cancel(operation, 'requested'), {
    operationId: operation.operationId,
    actionId: 'service_start',
    status: 'requested',
  });
});


test('v2 availability reflects per-action preflight results', () => {
  const value = buildOperatorV2LifecycleAvailabilityFromActions(
    'root', 'revision-real', 'generation-real', 'epoch-real',
    {
      install: { available: true, reasonCode: null },
      config: { available: false, reasonCode: 'permission_denied' },
      start: { available: true, reasonCode: null },
      stop: { available: true, reasonCode: null },
      restart: { available: false, reasonCode: 'dependency_blocked' },
      reload: { available: true, reasonCode: null },
      update_check: { available: true, reasonCode: null },
      update_download: { available: true, reasonCode: null },
    },
  );
  const install = value.capabilities.find((entry) => entry.id === 'service_install');
  const config = value.capabilities.find((entry) => entry.id === 'service_configure');
  const reload = value.capabilities.find((entry) => entry.id === 'service_reload');
  assert.equal(install.availability.available, true);
  assert.equal(config.availability.available, false);
  assert.equal(config.availability.reasonCode, 'permission_denied');
  assert.deepEqual(reload.availability, { supported: false, available: false, reasonCode: 'unsupported_capability' });
  assert.equal(value.mutationBindings.find((entry) => entry.actionId === 'service_install').expectedRevision, 'revision-real');
  assert.equal(value.mutationBindings.find((entry) => entry.actionId === 'service_configure').expectedRevision, null);
  assert.equal(value.mutationBindings.find((entry) => entry.actionId === 'service_reload').expectedRevision, null);
});

test('v2 reload availability stays closed even when the declared action can run', () => {
  const value = buildOperatorV2LifecycleAvailabilityFromActions(
    'root', 'revision-real', 'generation-real', 'epoch-real',
    { reload: { available: false, reasonCode: 'service_not_running' } },
  );
  assert.deepEqual(value.capabilities.find((entry) => entry.id === 'service_reload').availability, {
    supported: false,
    available: false,
    reasonCode: 'unsupported_capability',
  });
  assert.equal(value.mutationBindings.find((entry) => entry.actionId === 'service_reload').expectedRevision, null);
});


test('v2 discovery advertises only implemented read journeys', () => {
  const viewer = buildOperatorV2Discovery(['workspace:read']);
  assert.equal(viewer.capabilities.find((entry) => entry.id === 'read_overview').availability.available, true);
  assert.equal(viewer.capabilities.find((entry) => entry.id === 'read_graph').availability.available, true);
  assert.equal(viewer.capabilities.find((entry) => entry.id === 'read_logs').availability.available, false);
  assert.deepEqual(viewer.supportedJourneys, ['overview', 'detail', 'lifecycle', 'graph', 'variables', 'endpoints', 'health_history', 'inbox', 'queue', 'audit', 'logs', 'config', 'setup', 'declared_actions', 'updates']);
  const full = buildOperatorV2Discovery(['*']);
  assert.deepEqual(full.capabilities.find((entry) => entry.id === 'service_meta_read').availability.available, true);
});

test('metadata CAS discovery is additive, opt-in and permission-gated without a global atomic claim', () => {
  const defaultDiscovery = buildOperatorV2Discovery(['*']);
  assert.equal(defaultDiscovery.capabilities.some(capability => capability.id === 'service_meta_patch'), false);
  const admitted = buildOperatorV2Discovery(['*'], { metadataCas: true });
  const patch = admitted.capabilities.find(capability => capability.id === 'service_meta_patch');
  assert.equal(admitted.mutationSemantics, 'unavailable');
  assert.equal(patch.availability.available, true);
  assert.equal(patch.requiredProfile, 'operator');
  assert.deepEqual(patch.requiredScopes, ['service-lasso:read', 'service-lasso:config:write']);
  assert.deepEqual(patch.bindingRequirements, ['metadata_revision']);
  assert.equal(buildOperatorV2Discovery(['workspace:read'], { metadataCas: true }).capabilities.find(capability => capability.id === 'service_meta_patch').availability.reasonCode, 'permission_denied');
});
