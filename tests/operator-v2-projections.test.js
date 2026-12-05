import test from 'node:test';
import assert from 'node:assert/strict';
import { mkdir, writeFile, rm } from 'node:fs/promises';
import path from 'node:path';
import { startApiServer } from '../dist/server/index.js';
import { makeTempServicesRoot, writeManifest } from './test-helpers.js';
import { upsertOperatorInboxItem, mutateOperatorInboxItem } from '../dist/runtime/operator/inbox.js';
import { upsertOperatorActionItem, mutateOperatorActionItem } from '../dist/runtime/operator/action-queue.js';
import { appendAuditEvent } from '../dist/runtime/audit/store.js';
import { recordServiceHealthTransition } from '../dist/runtime/health/history.js';
import { getLifecycleState, setLifecycleState } from '../dist/runtime/lifecycle/store.js';
import { writeServiceMeta } from '../dist/runtime/state/meta.js';

const at = '2026-12-04T10:00:00.000Z';
test('real Core projects all nine read journeys and metadata CAS without source values', async () => {
  const { tempRoot, servicesRoot, workspaceRoot } = await makeTempServicesRoot('v2-projections-');
  const serviceRoot = await writeManifest(servicesRoot, 'projection-service', {
    id: 'projection-service', name: 'Projection', description: 'Projection fixture', depend_on: ['missing-dependency'],
    env: { NORMAL: 'value', API_TOKEN: 'PRIVATE_SENTINEL', EMPTY: '' }, ports: { http: 43219 },
    endpoints: [{ id: 'web', label: 'Web', kind: 'network', protocol: 'http', bind: '127.0.0.1', port: { default: 43219, strategy: 'fixed' } }],
  });
  const service = { serviceRoot, manifest: { id: 'projection-service' } };
  await recordServiceHealthTransition(service, { healthy: true, type: 'tcp', detail: 'healthy' });
  await recordServiceHealthTransition(service, { healthy: false, type: 'tcp', detail: 'PRIVATE_SENTINEL' });
  await upsertOperatorInboxItem(workspaceRoot, { dedupeKey: 'projection-failure', title: 'Failure', summary: 'Lifecycle failed', type: 'service', source: 'service', severity: 'error', relatedTarget: { serviceId: 'projection-service' } });
  await upsertOperatorActionItem(workspaceRoot, { dedupeKey: 'projection-queue', title: 'Check', summary: 'Review failure', severity: 'warning', source: { kind: 'failed_check', serviceId: 'projection-service', reference: null }, evidence: [{ label: 'private', value: 'PRIVATE_SENTINEL' }] });
  await appendAuditEvent({ workspaceRoot, source: 'runtime', action: 'projection.test', actor: 'operator', serviceId: 'projection-service', outcome: 'success', statusCode: 200, summary: 'Projection checked', metadata: { privateValue: 'PRIVATE_SENTINEL' } });
  await mkdir(path.join(serviceRoot, '.state'), { recursive: true });
  await writeFile(path.join(serviceRoot, '.state', 'action-runs.json'), JSON.stringify([{ runId: 'action-test', serviceId: 'projection-service', actionId: 'test', status: 'succeeded', startedAt: at, finishedAt: at, command: 'PRIVATE_SENTINEL', metadata: {}, message: 'PRIVATE_SENTINEL' }]));
  const hidden = await upsertOperatorInboxItem(workspaceRoot, { dedupeKey: 'projection-hidden', title: 'Hidden', summary: 'Hidden', type: 'service', source: 'service', severity: 'info', relatedTarget: { serviceId: 'projection-service' } });
  await mutateOperatorInboxItem(workspaceRoot, hidden.items.find(item => item.dedupeKey === 'projection-hidden').id, 'hide');
  const acknowledged = await upsertOperatorActionItem(workspaceRoot, { dedupeKey: 'projection-acknowledged', title: 'Done', summary: 'Done', severity: 'info', source: { kind: 'manual', serviceId: 'projection-service', reference: null } });
  await mutateOperatorActionItem(workspaceRoot, acknowledged.items.find(item => item.dedupeKey === 'projection-acknowledged').id, 'acknowledge');
  await appendAuditEvent({ workspaceRoot, source: 'runtime', action: 'projection.failure', actor: 'operator', serviceId: 'projection-service', outcome: 'failure', statusCode: 500, summary: 'Failure' });
  const { createEmptyServiceUpdateState } = await import('../dist/runtime/updates/state.js');
  await writeFile(path.join(serviceRoot, '.state', 'updates.json'), JSON.stringify({ ...createEmptyServiceUpdateState('projection-service'), lastCheck: { checkedAt: at, status: 'latest', reason: 'PRIVATE_SENTINEL' } }));
  let runtime = await startApiServer({ port: 0, servicesRoot, workspaceRoot });
  const read = async (suffix, options) => {
    const response = await fetch(runtime.url + '/api/operator/v2/' + suffix, options);
    const text = await response.text();
    assert.doesNotMatch(text, /PRIVATE_SENTINEL|"value"\s*:|"details"\s*:|"evidence"\s*:|"metadata"\s*:/);
    return { status: response.status, body: JSON.parse(text) };
  };
  const page = async suffix => { const result = await read(suffix); assert.equal(result.status, 200, JSON.stringify(result.body)); assert.equal(result.body.contractVersion, 'service-lasso-operator.v2'); return result.body.data; };
  const prefix = 'services/projection-service/';
  try {
    const graph = await page('graph');
    assert.ok(graph.rows.some(row => row.node.presence === 'missing'));
    assert.deepEqual(graph.rows.find(row => row.node.serviceId === 'projection-service').edges[0], { fromServiceId: 'missing-dependency', toServiceId: 'projection-service', kind: 'service', state: 'blocked' });
    const variables = await page(prefix + 'variables?scope=manifest');
    assert.deepEqual(variables.rows.map(row => [row.name, row.resolution]), [['NORMAL', 'set'], ['API_TOKEN', 'masked'], ['EMPTY', 'unset']]);
    const first = await page(prefix + 'variables?limit=1');
    const next = await page(prefix + 'variables?limit=1&cursor=' + first.nextCursor);
    assert.notDeepEqual(first.rows, next.rows);
    assert.equal((await read(prefix + 'variables?scope=global&limit=1&cursor=' + first.nextCursor)).status, 409);
    const endpoints = await page(prefix + 'endpoints');
    assert.ok(endpoints.rows.length > 0);
    assert.equal(endpoints.rows[0].availability.available, false);
    assert.ok((await page(prefix + 'health-history?status=unhealthy')).rows.every(row => row.status === 'unhealthy'));
    assert.equal((await page(prefix + 'health-history')).rows.length, 2);
    assert.equal((await page('inbox')).rows.filter(row => row.serviceId === 'projection-service').length, 1);
    assert.equal((await page('queue')).rows.length, 1);
    assert.equal((await page('queue?status=acknowledged')).rows.length, 1);
    assert.equal((await page('inbox?filter=hidden')).rows.length, 1);
    assert.ok((await page('audit?status=failure')).rows.every(row => row.status === 'failure'));
    assert.equal((await page(prefix + 'history?kind=update')).rows[0].status, 'latest');
    assert.equal((await page('audit?action=projection.test')).rows.length, 1);
    const remote = { 'x-service-lasso-internal-proxy': 'serviceadmin', 'x-service-lasso-proxy': 'serviceadmin', 'x-service-lasso-trusted-ingress': 'serviceadmin-loopback', 'x-service-lasso-client-address': '192.0.2.1', 'x-service-lasso-zitadel-user-id': 'viewer', 'x-service-lasso-zitadel-roles': 'viewer' };
    assert.equal((await read('audit', { headers: remote })).status, 403);
    const legacyDiscovery = (await read('discovery')).body.data;
    assert.equal(legacyDiscovery.capabilities.some(capability => capability.id === 'service_meta_patch'), false);
    assert.deepEqual((await read('discovery?cache=harmless')).body.data, legacyDiscovery);
    const casDiscovery = (await read('discovery?metadata=cas')).body.data;
    assert.equal(casDiscovery.mutationSemantics, 'unavailable');
    assert.equal(casDiscovery.capabilities.find(capability => capability.id === 'service_meta_patch').availability.available, true);
    assert.deepEqual(casDiscovery.capabilities.find(capability => capability.id === 'service_meta_patch').bindingRequirements, ['metadata_revision']);
    assert.equal((await read('discovery?metadata=cas', { headers: remote })).body.data.capabilities.find(capability => capability.id === 'service_meta_patch').availability.reasonCode, 'permission_denied');
    for (const invalid of ['discovery?metadata=other', 'discovery?metadata=cas&metadata=cas']) assert.equal((await read(invalid)).status, 400);
    const history = await page(prefix + 'history?kind=action');
    assert.equal(history.rows[0].kind, 'action');
    const services = await page('services');
    assert.equal(services.rows[0].inboxUnread, 1);
    assert.equal(services.rows[0].queuePending, 1);
    const initial = (await read(prefix + 'meta')).body.data;
    assert.equal((await read(prefix + 'meta', { method: 'PATCH', headers: { ...remote, 'content-type': 'application/json' }, body: JSON.stringify({ expectedRevision: initial.sourceRevision, favorite: true }) })).status, 403);
    const patch = body => read(prefix + 'meta', { method: 'PATCH', headers: { 'content-type': 'application/json' }, body: JSON.stringify(body) });
    for (const invalid of [{ expectedRevision: initial.sourceRevision }, { expectedRevision: initial.sourceRevision, favorite: null }, { expectedRevision: initial.sourceRevision, position: { x: 1.5, y: 2 } }, { expectedRevision: initial.sourceRevision, position: { x: 100001, y: 2 } }, { expectedRevision: initial.sourceRevision, position: { x: 1, y: -100001 } }, { expectedRevision: initial.sourceRevision, favorite: true, extra: 1 }]) assert.equal((await patch(invalid)).status, 400);
    const results = await Promise.all([true, false].map(favorite => patch({ expectedRevision: initial.sourceRevision, favorite, position: { x: 10, y: 20 } })));
    assert.deepEqual(results.map(result => result.status).sort(), [200, 409]);
    let meta = (await read(prefix + 'meta')).body.data;
    assert.equal((await patch({ expectedRevision: meta.sourceRevision, favorite: false })).status, 200);
    meta = (await read(prefix + 'meta')).body.data;
    assert.deepEqual(meta.position, { x: 10, y: 20 });
    await writeServiceMeta(serviceRoot, { favorite: true });
    assert.equal((await patch({ expectedRevision: meta.sourceRevision, favorite: false })).status, 409);
    meta = (await read(prefix + 'meta')).body.data;
    assert.equal((await patch({ expectedRevision: meta.sourceRevision, position: null })).status, 200);
    await runtime.stop();
    runtime = await startApiServer({ port: 0, servicesRoot, workspaceRoot });
    meta = (await read(prefix + 'meta')).body.data;
    assert.equal(meta.favorite, true); assert.equal(meta.position, null);
    const noOp = await patch({ expectedRevision: meta.sourceRevision, favorite: meta.favorite });
    assert.equal(noOp.body.data.sourceRevision, meta.sourceRevision);
    const fractional = await fetch(runtime.url + '/api/services/projection-service/meta', { method: 'PATCH', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ dependencyGraphPosition: { x: 1.25, y: 2.5 } }) });
    assert.equal(fractional.status, 200);
    assert.equal((await read(prefix + 'meta')).status, 503);
    const legacy = await fetch(runtime.url + '/api/services/projection-service/meta', { method: 'PATCH', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ favorite: false }) });
    assert.equal(legacy.status, 200);
    assert.deepEqual((await legacy.json()).meta.dependencyGraphPosition, { x: 1.25, y: 2.5 });
    await writeServiceMeta(serviceRoot, { dependencyGraphPosition: null });
    await writeFile(path.join(serviceRoot, '.state', 'meta.json'), '{broken');
    assert.equal((await read(prefix + 'meta')).status, 503);
    await writeFile(path.join(serviceRoot, '.state', 'health.json'), '{broken');
    assert.equal((await read(prefix + 'health-history')).status, 503);
    await writeFile(path.join(workspaceRoot, '.state', 'operator-actions.json'), '{broken');
    assert.equal((await read('queue')).status, 503);
    const partialServices = await page('services');
    assert.equal(partialServices.rows[0].queuePending, null);
    assert.equal(partialServices.rows[0].inboxUnread, 1);
    const partialDetail = (await read('services/projection-service')).body.data;
    assert.equal(partialDetail.summary.queuePending, null);
    await writeFile(path.join(workspaceRoot, '.state', 'operator-inbox.json'), '{broken');
    assert.equal((await read('inbox')).status, 503);
    assert.equal((await page('services')).rows[0].inboxUnread, null);
  } finally { await runtime.stop(); await rm(tempRoot, { recursive: true, force: true }); }
});

test('confirmed v2 start creates matching lifecycle history, audit and live endpoints', async () => {
  const { ensureTestSecretsBrokerReady } = await import('./test-helpers.js');
  const { tempRoot, servicesRoot, workspaceRoot } = await makeTempServicesRoot('v2-projection-lifecycle-');
  await writeManifest(servicesRoot, 'projection-live', {
    id: 'projection-live', name: 'Live projection', description: 'Real guarded lifecycle fixture',
    executable: process.execPath, args: ['-e', 'setInterval(()=>{},1000)'], healthcheck: { type: 'process' },
    endpoints: [{ id: 'web', kind: 'network', protocol: 'http', bind: '127.0.0.1', port: { default: 43229, strategy: 'automatic' } }],
    setup: { steps: { marker: { executable: process.execPath, args: ['-e', '0'], rerun: 'always' } } },
  });
  await writeManifest(servicesRoot, 'projection-failure', { id: 'projection-failure', name: 'Failure', description: 'Induced lifecycle failure', executable: path.join(tempRoot, 'missing-command') });
  await ensureTestSecretsBrokerReady(workspaceRoot);
  const runtime = await startApiServer({ port: 0, servicesRoot, workspaceRoot });
  const base = '/api/operator/v2/services/projection-live';
  const call = async (route, body) => {
    const response = await fetch(runtime.url + route, body === undefined ? {} : { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(body) });
    const result = await response.json();
    assert.equal(response.status, 200, JSON.stringify(result));
    return result.data ?? result;
  };
  try {
    const failure = await fetch(runtime.url + '/api/services/projection-failure/start', { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ confirm: true }) });
    assert.notEqual(failure.status, 200);
    assert.ok((await call('/api/operator/v2/inbox?serviceId=projection-failure')).rows.some(row => row.visibility === 'visible'));
    const availability = await call(base + '/lifecycle-availability');
    const preview = await call(base + '/preview', { actionId: 'service_start', definitionRevision: availability.definitionRevision, expectedRevision: availability.definitionRevision, input: {} });
    const execution = await call(base + '/execute', { planId: preview.planId, idempotencyKey: 'projection-start-2065', expectedRevision: preview.expectedRevision, confirmationId: preview.confirmation.id, confirmationResponse: preview.confirmation.phraseKey });
    let readback;
    for (let attempt = 0; attempt < 100; attempt++) {
      readback = await call('/api/operator/v2/operations/' + execution.operation.operationId);
      if (readback.operation.outcome !== null) break;
      await new Promise(resolve => setTimeout(resolve, 20));
    }
    assert.equal(readback.operation.status, 'succeeded', JSON.stringify(readback));
    const history = await call(base + '/history?kind=lifecycle');
    const operation = history.rows.find(row => row.rowId === execution.operation.operationId);
    assert.equal(operation.status, readback.operation.status);
    assert.equal(operation.outcome, readback.operation.outcome);
    assert.ok((await call('/api/operator/v2/audit?serviceId=projection-live')).rows.length > 0);
    const endpoints = await call(base + '/endpoints');
    assert.ok(endpoints.rows.some(row => Number.isInteger(row.port) && row.availability.available));
    // Existing setup execution is a genuine source for the merged history.
    await call('/api/services/projection-live/stop', { confirm: true });
    await call('/api/services/projection-live/setup/run/marker', { confirm: true });
    assert.ok((await call(base + '/history?kind=setup')).rows.some(row => row.status === 'succeeded'));
  } finally {
    await fetch(runtime.url + '/api/services/projection-live/stop', { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ confirm: true }) }).catch(() => {});
    await runtime.stop(); await rm(tempRoot, { recursive: true, force: true });
  }
});

test('projection graph fragments preserve direction, dual provider edges and bounded windows', async () => {
  const { projectGraph, projectEndpoints, projectionPage, projectOperations } = await import('../dist/server/operator-v2-projections.js');
  const { DependencyGraph, createServiceRegistry } = await import('../dist/runtime/manager/DependencyGraph.js');
  const services = Array.from({ length: 18 }, (_, index) => ({ manifest: { id: `source-${String(index).padStart(2, '0')}`, name: 'Source', provides: index === 0 ? { runtime: '1.0.0' } : undefined } }));
  services.push({ manifest: { id: 'target', name: 'Target', depend_on: services.map(service => service.manifest.id), requires: { runtime: '*' } } });
  const graph = projectGraph(services, new DependencyGraph(createServiceRegistry(services)));
  const target = graph.filter(group => group.node.serviceId === 'target');
  assert.deepEqual(target.map(group => [group.edgeOffset, group.edgeTotal, group.complete]), [[0, 19, false], [16, 19, true]]);
  assert.deepEqual(target[0].edges.slice(0, 2).map(edge => edge.kind), ['provider', 'service']);
  assert.ok(target.flatMap(group => group.edges).every(edge => edge.toServiceId === 'target'));
  assert.equal(projectEndpoints({ endpoints: [{ label: 'Waiting', protocol: 'tcp' }] }, false, {})[0].port, null);
  const endpoints = projectEndpoints({ endpoints: [
    { id: 'bound', kind: 'network', label: 'Bound', protocol: 'tcp', port: 43210 },
    { id: 'other', kind: 'network', label: 'Other', protocol: 'tcp', port: 43210 },
    { id: 'no-port', kind: 'url', label: 'TCP URL', url: 'tcp://127.0.0.1' },
    { id: 'alias', kind: 'url', label: 'Alias', url: 'tcp://127.0.0.1:43210', target: 'bound' },
  ] }, true, { bound: 43210 });
  assert.deepEqual(endpoints.map(row => [row.port, row.availability.available]), [[43210, true], [43210, false], [null, false], [43210, true]]);
  const setupRows = projectOperations([{ operationId: 'setup-operation', action: 'setup_step_run', targetIds: ['target'], status: 'succeeded', phase: 'guarded_result_reconciled', outcome: 'succeeded', createdAt: at, completedAt: at, summary: 'Setup complete' }], 'target');
  assert.equal(setupRows[0].phase, 'completed');
  const query = new URLSearchParams('limit=1');
  const first = projectionPage([{ id: 1 }, { id: 2 }], query, 'same-actor');
  const continuation = new URLSearchParams({ limit: '1', cursor: first.nextCursor });
  assert.deepEqual(projectionPage([{ id: 0 }, { id: 1 }, { id: 2 }], continuation, 'same-actor').rows, [{ id: 2 }]);
  assert.throws(() => projectionPage([], continuation, 'different-actor'), /snapshot expired/);
});

test('projection cursors cannot cross safe synthetic workspace instances or restarts', async () => {
  const roots = await Promise.all(['a', 'b'].map(label => makeTempServicesRoot('v2-cursor-' + label + '-')));
  for (const [index, root] of roots.entries()) await writeManifest(root.servicesRoot, 'cursor-service', { id: 'cursor-service', name: 'Cursor', description: 'Safe synthetic cursor fixture', env: { ['SYNTHETIC_' + index + '_A']: 'set', ['SYNTHETIC_' + index + '_B']: 'set' } });
  let first = await startApiServer({ port: 0, ...roots[0], runtimeGenerationId: 'synthetic-shared-generation' });
  const second = await startApiServer({ port: 0, ...roots[1], runtimeGenerationId: 'synthetic-shared-generation' });
  const suffix = '/api/operator/v2/services/cursor-service/variables?scope=manifest&limit=1';
  try {
    const firstPage = await (await fetch(first.url + suffix)).json();
    const cursor = encodeURIComponent(firstPage.data.nextCursor);
    const cross = await fetch(second.url + suffix + '&cursor=' + cursor);
    assert.equal(cross.status, 409);
    assert.doesNotMatch(await cross.text(), /SYNTHETIC_0/);
    await first.stop();
    first = await startApiServer({ port: 0, ...roots[0], runtimeGenerationId: 'synthetic-shared-generation' });
    assert.equal((await fetch(first.url + suffix + '&cursor=' + cursor)).status, 409);
  } finally {
    await first.stop(); await second.stop();
    await Promise.all(roots.map(root => rm(root.tempRoot, { recursive: true, force: true })));
  }
});

test('unknown setup outcome and unrelated corrupt update source cannot blank lifecycle history', async () => {
  const { readProjectionHistory } = await import('../dist/server/operator-v2-projections.js');
  const { tempRoot, servicesRoot } = await makeTempServicesRoot('v2-history-scope-');
  const serviceRoot = await writeManifest(servicesRoot, 'history-scope', { id: 'history-scope', name: 'History', description: 'Safe history scope fixture' });
  await mkdir(path.join(serviceRoot, '.state'), { recursive: true });
  await writeFile(path.join(serviceRoot, '.state', 'updates.json'), '{broken');
  const service = { serviceRoot, manifest: { id: 'history-scope' } };
  const base = { targetIds: ['history-scope'], createdAt: at, completedAt: at, summary: 'Synthetic persisted operation metadata' };
  const operations = [
    { ...base, operationId: 'lifecycle-unknown', action: 'service_start', status: 'unknown_after_crash', phase: 'unknown_after_crash', outcome: 'unknown_after_crash' },
    { ...base, operationId: 'setup-unknown', action: 'setup_step_run', status: 'unknown_after_crash', phase: 'unknown_after_crash', outcome: 'unknown_after_crash' },
  ];
  try {
    const history = await readProjectionHistory(service, getLifecycleState('history-scope'), operations, 'lifecycle');
    assert.equal(history.length, 1);
    assert.equal(history[0].status, 'unknown_after_crash');
    assert.equal(history[0].outcome, 'unknown_after_crash');
    await assert.rejects(readProjectionHistory(service, getLifecycleState('history-scope'), operations, 'setup'), error => error.code === 'source_unavailable' && error.statusCode === 503);
    await assert.rejects(readProjectionHistory(service, getLifecycleState('history-scope'), operations, 'update'), error => error.code === 'source_corrupt');
  } finally { await rm(tempRoot, { recursive: true, force: true }); }
});
