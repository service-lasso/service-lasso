import test from 'node:test';
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { readFile, rm, stat } from 'node:fs/promises';
import path from 'node:path';
import { resetLifecycleState } from '../dist/runtime/lifecycle/store.js';
import { startApiServer } from '../dist/server/index.js';
import { diffConfigContents, redactConfigHistoryLine } from '../dist/server/operator-v2-config-history.js';
import { makeTempServicesRoot, writeManifest } from './test-helpers.js';

const serviceId = 'config-history-fixture';
const base = '/api/services/' + serviceId + '/config';
const v2 = '/api/operator/v2/services/' + serviceId + '/config';
const viewer = { 'x-service-lasso-internal-proxy': 'serviceadmin', 'x-service-lasso-proxy': 'serviceadmin',
  'x-service-lasso-trusted-ingress': 'serviceadmin-loopback', 'x-service-lasso-client-address': '192.0.2.1',
  'x-service-lasso-zitadel-user-id': 'config-viewer', 'x-service-lasso-zitadel-roles': 'viewer' };
const hash = value => createHash('sha256').update(value).digest('hex');

test('config diff reports added, removed and context lines with key redaction', () => {
  const backup = 'alpha\nbeta\n"apiToken": "first-secret-value"\nomega';
  const current = 'alpha\nBETA\n"apiToken": "second-secret-value"\nomega\ndelta';
  const diff = diffConfigContents(backup, current);
  assert.deepEqual(diff.lines.map(line => line.kind), ['context', 'removed', 'added', 'context', 'context', 'added']);
  assert.equal(diff.lines[1].text, 'beta');
  assert.equal(diff.lines[2].text, 'BETA');
  assert.equal(diff.lines[3].text, '"apiToken": "[redacted]"');
  assert.equal(diff.summary.added, 2);
  assert.equal(diff.summary.removed, 1);
  assert.equal(diff.truncated, false);
  assert.doesNotMatch(JSON.stringify(diff), /first-secret-value|second-secret-value/);
});

test('config redaction keeps the key and bounds diff lines and output count', () => {
  assert.equal(redactConfigHistoryLine('  "apiToken": "super-secret-value",'), '  "apiToken": "[redacted]",');
  assert.equal(redactConfigHistoryLine('API_TOKEN=raw-value'), 'API_TOKEN=[redacted]');
  assert.equal(redactConfigHistoryLine('safe=value'), 'safe=value');

  const long = 'x'.repeat(5000);
  const bounded = diffConfigContents(`"safe": "${long}"`, '"safe": "short"');
  assert.equal(bounded.truncated, true);
  assert.equal(bounded.lines.some(line => line.text.length > 4096), false);
  assert.equal(bounded.lines.find(line => line.kind === 'removed').text.length, 4096);

  const backup = Array.from({ length: 600 }, (_, index) => `backup-${index}`).join('\n');
  const current = Array.from({ length: 600 }, (_, index) => `current-${index}`).join('\n');
  const large = diffConfigContents(backup, current);
  assert.equal(large.lines.length, 400);
  assert.equal(large.truncated, true);
  assert.equal(large.summary.added, 600);
  assert.equal(large.summary.removed, 600);
});

async function fixture() {
  resetLifecycleState();
  const root = await makeTempServicesRoot('operator-v2-config-history-');
  const manifest = { id: serviceId, name: 'Config history fixture', description: 'Original configuration',
    version: '1.0.0', enabled: true, autostart: false, env: { DEMO_TOKEN: 'ORIGINAL_SECRET_VALUE' },
    healthcheck: { type: 'process' } };
  await writeManifest(root.servicesRoot, serviceId, manifest);
  const runtime = await startApiServer({ port: 0, ...root, autostart: false, monitor: false, updateScheduler: false });
  const request = async (route, options = {}) => {
    const { method = 'GET', body, headers = {} } = options;
    const response = await fetch(runtime.url + route, { method,
      headers: { ...(body === undefined ? {} : { 'content-type': 'application/json' }), ...headers },
      ...(body === undefined ? {} : { body: JSON.stringify(body) }) });
    const text = await response.text();
    let parsed;
    try { parsed = JSON.parse(text); } catch { parsed = text; }
    return { status: response.status, body: parsed, text };
  };
  const save = (content, reason) => request(base, { method: 'PUT', body: { content, actor: 'test-actor', reason } });
  const close = async () => { await runtime.stop(); resetLifecycleState(); await rm(root.tempRoot, { recursive: true, force: true }); };
  return { ...root, manifest, request, save, close };
}

async function completed(f, operationId) {
  for (let attempt = 0; attempt < 150; attempt += 1) {
    const result = await f.request('/api/operator/v2/operations/' + operationId);
    assert.equal(result.status, 200);
    if (['succeeded', 'failed', 'cancelled', 'skipped', 'unknown_after_crash'].includes(result.body.data.operation.status)) {
      return result.body.data.operation;
    }
    await new Promise(resolve => setTimeout(resolve, 20));
  }
  assert.fail('config restore did not reach a terminal state');
}

test('config history lists bounded backups without content and supports stable paging', async () => {
  const f = await fixture();
  try {
    const second = { ...f.manifest, description: 'Second configuration', env: { DEMO_TOKEN: 'SECOND_SECRET_VALUE' } };
    const third = { ...f.manifest, description: 'Current configuration', env: { DEMO_TOKEN: 'THIRD_SECRET_VALUE' } };
    assert.equal((await f.save(JSON.stringify(second, null, 2) + '\n', 'save-initial-to-second')).status, 200);
    assert.equal((await f.save(JSON.stringify(third, null, 2) + '\n', 'save-second-to-current')).status, 200);

    const list = await f.request(v2 + '/backups');
    assert.equal(list.status, 200);
    assert.equal(list.body.data.serviceId, serviceId);
    assert.equal(list.body.data.revisions.length, 2);
    assert.equal(list.body.data.page.nextCursor, null);
    const currentContent = await readFile(path.join(f.servicesRoot, serviceId, 'service.json'), 'utf8');
    assert.equal(list.body.data.currentHash, hash(currentContent));
    for (const revision of list.body.data.revisions) {
      assert.match(revision.revisionId, /^[A-Za-z0-9._-]{1,128}$/);
      assert.equal('content' in revision, false);
      assert.equal(typeof revision.createdAt, 'string');
      assert.equal(typeof revision.actor, 'string');
      assert.equal(revision.validationStatus, 'valid');
    }
    assert.doesNotMatch(list.text, /ORIGINAL_SECRET_VALUE|SECOND_SECRET_VALUE|THIRD_SECRET_VALUE/);
    assert.doesNotMatch(list.text, new RegExp(f.servicesRoot.replaceAll('\\', '\\\\')));

    const firstPage = await f.request(v2 + '/backups?limit=1');
    assert.equal(firstPage.status, 200);
    assert.equal(firstPage.body.data.revisions.length, 1);
    assert.equal(typeof firstPage.body.data.page.nextCursor, 'string');
    const secondPage = await f.request(v2 + '/backups?limit=1&cursor=' + encodeURIComponent(firstPage.body.data.page.nextCursor));
    assert.equal(secondPage.status, 200);
    assert.equal(secondPage.body.data.revisions.length, 1);
    assert.notEqual(secondPage.body.data.revisions[0].revisionId, firstPage.body.data.revisions[0].revisionId);
    assert.equal((await f.request(v2 + '/backups?unknown=1')).status, 400);
  } finally { await f.close(); }
});

test('config diff returns bounded redacted lines and refuses unknown or traversal revisions', async () => {
  const f = await fixture();
  try {
    const second = { ...f.manifest, description: 'Second configuration', env: { DEMO_TOKEN: 'SECOND_SECRET_VALUE' } };
    const third = { ...f.manifest, description: 'Current configuration', env: { DEMO_TOKEN: 'THIRD_SECRET_VALUE' } };
    await f.save(JSON.stringify(second, null, 2) + '\n', 'save-initial-to-second');
    await f.save(JSON.stringify(third, null, 2) + '\n', 'save-second-to-current');
    const list = await f.request(v2 + '/backups');
    const original = list.body.data.revisions.find(revision => revision.reason === 'save-initial-to-second');
    assert.ok(original);

    const diff = await f.request(v2 + '/backups/' + encodeURIComponent(original.revisionId) + '/diff');
    assert.equal(diff.status, 200);
    assert.equal(diff.body.data.serviceId, serviceId);
    assert.equal(diff.body.data.revisionId, original.revisionId);
    assert.equal(diff.body.data.backupHash, original.previousHash);
    assert.equal(diff.body.data.currentHash, list.body.data.currentHash);
    assert.equal(diff.body.data.truncated, false);
    assert.ok(diff.body.data.lines.some(line => line.kind === 'removed' && line.text.includes('Original configuration')));
    assert.ok(diff.body.data.lines.some(line => line.text.includes('"DEMO_TOKEN": "[redacted]"')));
    assert.doesNotMatch(diff.text, /ORIGINAL_SECRET_VALUE|SECOND_SECRET_VALUE|THIRD_SECRET_VALUE/);

    assert.equal((await f.request(v2 + '/backups/unknown-revision/diff')).status, 404);
    assert.equal((await f.request(v2 + '/backups/' + encodeURIComponent('../../etc/passwd') + '/diff')).status, 404);
    assert.equal((await f.request(v2 + '/backups/' + encodeURIComponent('bad$id') + '/diff')).status, 404);
    assert.equal((await f.request(v2 + '/backups/' + encodeURIComponent(original.revisionId) + '/diff?extra=1')).status, 400);
  } finally { await f.close(); }
});

test('config drift is a closed projection without host paths', async () => {
  const f = await fixture();
  try {
    const drift = await f.request(v2 + '/drift');
    assert.equal(drift.status, 200);
    assert.equal(drift.body.data.serviceId, serviceId);
    assert.equal(typeof drift.body.data.checkedAt, 'string');
    assert.equal(typeof drift.body.data.configured, 'boolean');
    assert.deepEqual(Object.keys(drift.body.data.summary).sort(), ['changed', 'drifted', 'missing', 'total', 'unchanged', 'unmanaged']);
    assert.ok(Array.isArray(drift.body.data.files));
    for (const file of drift.body.data.files) {
      assert.equal('absolutePath' in file, false);
      assert.equal(typeof file.path, 'string');
    }
    assert.doesNotMatch(drift.text, new RegExp(f.servicesRoot.replaceAll('\\', '\\\\')));
    assert.equal((await f.request(v2 + '/drift?extra=1')).status, 400);
  } finally { await f.close(); }
});

test('config restore preview and execute restore content, create a backup and replay idempotently', async () => {
  const f = await fixture();
  try {
    const second = { ...f.manifest, description: 'Second configuration', env: { DEMO_TOKEN: 'SECOND_SECRET_VALUE' } };
    const third = { ...f.manifest, description: 'Current configuration', env: { DEMO_TOKEN: 'THIRD_SECRET_VALUE' } };
    await f.save(JSON.stringify(second, null, 2) + '\n', 'save-initial-to-second');
    await f.save(JSON.stringify(third, null, 2) + '\n', 'save-second-to-current');
    const listBefore = await f.request(v2 + '/backups');
    const original = listBefore.body.data.revisions.find(revision => revision.reason === 'save-initial-to-second');
    assert.ok(original);
    const form = await f.request('/api/operator/v2/services/' + serviceId + '/config-form');
    assert.equal(form.status, 200);

    const preview = await f.request(v2 + '/backups/' + encodeURIComponent(original.revisionId) + '/restore/preview',
      { method: 'POST', body: { expectedRevision: form.body.data.definitionRevision } });
    assert.equal(preview.status, 200, JSON.stringify(preview.body));
    const plan = preview.body.data;
    assert.equal(plan.revisionId, original.revisionId);
    assert.equal(plan.expectedRevision, form.body.data.definitionRevision);
    assert.equal(plan.backupHash, original.previousHash);
    assert.equal(plan.currentHash, listBefore.body.data.currentHash);
    assert.equal(typeof plan.diffSummary.added, 'number');
    assert.equal(typeof plan.diffSummary.removed, 'number');
    assert.equal(plan.confirmation.required, true);
    assert.equal(typeof plan.confirmation.id, 'string');
    assert.equal(typeof plan.confirmation.phraseKey, 'string');
    assert.doesNotMatch(preview.text, /ORIGINAL_SECRET_VALUE|SECOND_SECRET_VALUE|THIRD_SECRET_VALUE/);

    assert.equal((await f.request(v2 + '/backups/' + encodeURIComponent(original.revisionId) + '/restore/preview',
      { method: 'POST', body: { expectedRevision: form.body.data.definitionRevision, extra: 'x' } })).status, 400);
    assert.equal((await f.request(v2 + '/backups/' + encodeURIComponent(original.revisionId) + '/restore/preview',
      { method: 'POST', body: { expectedRevision: 'stale' } })).status, 409);
    assert.equal((await f.request(v2 + '/backups/' + encodeURIComponent(original.revisionId) + '/restore/preview',
      { method: 'POST', body: { expectedRevision: form.body.data.definitionRevision }, headers: viewer })).status, 403);

    const execution = { planId: plan.planId, expectedRevision: plan.expectedRevision, idempotencyKey: 'config-restore-proof-2026',
      confirmationId: plan.confirmation.id, confirmationResponse: plan.confirmation.phraseKey };
    const wrong = await f.request(v2 + '/backups/' + encodeURIComponent(original.revisionId) + '/restore/execute',
      { method: 'POST', body: { ...execution, confirmationResponse: plan.confirmation.phraseKey + '-wrong' } });
    assert.equal(wrong.status, 409);
    assert.equal((await f.request(v2 + '/backups/' + encodeURIComponent(original.revisionId) + '/restore/execute',
      { method: 'POST', body: execution, headers: viewer })).status, 403);
    assert.equal((await f.request(v2 + '/backups/' + encodeURIComponent(original.revisionId) + '/restore/execute',
      { method: 'POST', body: { ...execution, extra: 'x' } })).status, 400);

    const executed = await f.request(v2 + '/backups/' + encodeURIComponent(original.revisionId) + '/restore/execute',
      { method: 'POST', body: execution });
    assert.equal(executed.status, 200, JSON.stringify(executed.body));
    const operation = await completed(f, executed.body.data.operation.operationId);
    assert.equal(operation.status, 'succeeded');
    assert.equal(operation.outcome, 'succeeded');

    const restored = JSON.parse(await readFile(path.join(f.servicesRoot, serviceId, 'service.json'), 'utf8'));
    assert.equal(restored.description, 'Original configuration');
    assert.deepEqual(restored.env, { DEMO_TOKEN: 'ORIGINAL_SECRET_VALUE' });

    const listAfter = await f.request(v2 + '/backups');
    assert.equal(listAfter.body.data.revisions.length, listBefore.body.data.revisions.length + 1);
    assert.ok(listAfter.body.data.revisions.some(revision => revision.reason === 'restore ' + original.revisionId));

    const replay = await f.request(v2 + '/backups/' + encodeURIComponent(original.revisionId) + '/restore/execute',
      { method: 'POST', body: execution });
    assert.equal(replay.status, 200);
    assert.equal(replay.body.data.operation.operationId, executed.body.data.operation.operationId);
  } finally { await f.close(); }
});

test('config restore refuses a wrong confirmation phrase without writing config or a backup', async () => {
  const f = await fixture();
  try {
    const second = { ...f.manifest, description: 'Second configuration', env: { DEMO_TOKEN: 'SECOND_SECRET_VALUE' } };
    const third = { ...f.manifest, description: 'Current configuration', env: { DEMO_TOKEN: 'THIRD_SECRET_VALUE' } };
    await f.save(JSON.stringify(second, null, 2) + '\n', 'save-initial-to-second');
    await f.save(JSON.stringify(third, null, 2) + '\n', 'save-second-to-current');
    const listBefore = await f.request(v2 + '/backups');
    const original = listBefore.body.data.revisions.find(revision => revision.reason === 'save-initial-to-second');
    assert.ok(original);
    const form = await f.request('/api/operator/v2/services/' + serviceId + '/config-form');
    assert.equal(form.status, 200);
    const preview = await f.request(v2 + '/backups/' + encodeURIComponent(original.revisionId) + '/restore/preview',
      { method: 'POST', body: { expectedRevision: form.body.data.definitionRevision } });
    assert.equal(preview.status, 200, JSON.stringify(preview.body));
    const plan = preview.body.data;
    const manifestPath = path.join(f.servicesRoot, serviceId, 'service.json');
    const beforeContent = await readFile(manifestPath, 'utf8');

    const wrong = await f.request(v2 + '/backups/' + encodeURIComponent(original.revisionId) + '/restore/execute',
      { method: 'POST', body: { planId: plan.planId, expectedRevision: plan.expectedRevision,
        idempotencyKey: 'config-restore-wrong-phrase-2026', confirmationId: plan.confirmation.id,
        confirmationResponse: plan.confirmation.phraseKey + '-wrong' } });
    assert.notEqual(wrong.status, 200);
    assert.equal(wrong.status, 409);
    assert.equal(wrong.body.error.code, 'confirmation_required');

    assert.equal(await readFile(manifestPath, 'utf8'), beforeContent);
    const listAfter = await f.request(v2 + '/backups');
    assert.equal(listAfter.body.data.revisions.length, listBefore.body.data.revisions.length);
    assert.equal(listAfter.body.data.revisions.some(revision => revision.reason === 'restore ' + original.revisionId), false);
  } finally { await f.close(); }
});

test('config restore preview and execute reject extra or missing body fields as invalid requests', async () => {
  const f = await fixture();
  try {
    const second = { ...f.manifest, description: 'Second configuration', env: { DEMO_TOKEN: 'SECOND_SECRET_VALUE' } };
    const third = { ...f.manifest, description: 'Current configuration', env: { DEMO_TOKEN: 'THIRD_SECRET_VALUE' } };
    await f.save(JSON.stringify(second, null, 2) + '\n', 'save-initial-to-second');
    await f.save(JSON.stringify(third, null, 2) + '\n', 'save-second-to-current');
    const list = await f.request(v2 + '/backups');
    const original = list.body.data.revisions.find(revision => revision.reason === 'save-initial-to-second');
    assert.ok(original);
    const form = await f.request('/api/operator/v2/services/' + serviceId + '/config-form');
    assert.equal(form.status, 200);
    const previewRoute = v2 + '/backups/' + encodeURIComponent(original.revisionId) + '/restore/preview';
    const executeRoute = v2 + '/backups/' + encodeURIComponent(original.revisionId) + '/restore/execute';

    const preview = await f.request(previewRoute, { method: 'POST', body: { expectedRevision: form.body.data.definitionRevision } });
    assert.equal(preview.status, 200, JSON.stringify(preview.body));
    const plan = preview.body.data;
    const execution = { planId: plan.planId, expectedRevision: plan.expectedRevision, idempotencyKey: 'config-restore-body-2026',
      confirmationId: plan.confirmation.id, confirmationResponse: plan.confirmation.phraseKey };

    const extraPreview = await f.request(previewRoute,
      { method: 'POST', body: { expectedRevision: form.body.data.definitionRevision, extra: 'x' } });
    assert.equal(extraPreview.status, 400);
    assert.equal(extraPreview.body.error.code, 'invalid_request');
    const missingPreview = await f.request(previewRoute, { method: 'POST', body: {} });
    assert.equal(missingPreview.status, 400);
    assert.equal(missingPreview.body.error.code, 'invalid_request');
    const extraExecute = await f.request(executeRoute, { method: 'POST', body: { ...execution, extra: 'x' } });
    assert.equal(extraExecute.status, 400);
    assert.equal(extraExecute.body.error.code, 'invalid_request');
    const { confirmationResponse: _missing, ...missingExecute } = execution;
    const missingExecuteResult = await f.request(executeRoute, { method: 'POST', body: missingExecute });
    assert.equal(missingExecuteResult.status, 400);
    assert.equal(missingExecuteResult.body.error.code, 'invalid_request');
  } finally { await f.close(); }
});

test('config restore preview denies an actor without service:configure', async () => {
  const f = await fixture();
  try {
    const second = { ...f.manifest, description: 'Second configuration', env: { DEMO_TOKEN: 'SECOND_SECRET_VALUE' } };
    const third = { ...f.manifest, description: 'Current configuration', env: { DEMO_TOKEN: 'THIRD_SECRET_VALUE' } };
    await f.save(JSON.stringify(second, null, 2) + '\n', 'save-initial-to-second');
    await f.save(JSON.stringify(third, null, 2) + '\n', 'save-second-to-current');
    const list = await f.request(v2 + '/backups');
    const original = list.body.data.revisions.find(revision => revision.reason === 'save-initial-to-second');
    assert.ok(original);
    const form = await f.request('/api/operator/v2/services/' + serviceId + '/config-form');
    assert.equal(form.status, 200);
    const denied = await f.request(v2 + '/backups/' + encodeURIComponent(original.revisionId) + '/restore/preview',
      { method: 'POST', body: { expectedRevision: form.body.data.definitionRevision }, headers: viewer });
    assert.equal(denied.status, 403);
    assert.equal(denied.body.error.code, 'permission_denied');
  } finally { await f.close(); }
});

test('config restore refuses a stale current hash after preview', async () => {
  const f = await fixture();
  try {
    const second = { ...f.manifest, description: 'Second configuration' };
    const third = { ...f.manifest, description: 'Current configuration' };
    await f.save(JSON.stringify(second, null, 2) + '\n', 'save-initial-to-second');
    await f.save(JSON.stringify(third, null, 2) + '\n', 'save-second-to-current');
    const list = await f.request(v2 + '/backups');
    const original = list.body.data.revisions.find(revision => revision.reason === 'save-initial-to-second');
    const form = await f.request('/api/operator/v2/services/' + serviceId + '/config-form');
    const preview = await f.request(v2 + '/backups/' + encodeURIComponent(original.revisionId) + '/restore/preview',
      { method: 'POST', body: { expectedRevision: form.body.data.definitionRevision } });
    assert.equal(preview.status, 200);

    const changed = { ...f.manifest, description: 'Changed after preview' };
    assert.equal((await f.save(JSON.stringify(changed, null, 2) + '\n', 'save-after-preview')).status, 200);
    const execution = { planId: preview.body.data.planId, expectedRevision: preview.body.data.expectedRevision,
      idempotencyKey: 'config-restore-stale-2026', confirmationId: preview.body.data.confirmation.id,
      confirmationResponse: preview.body.data.confirmation.phraseKey };
    const stale = await f.request(v2 + '/backups/' + encodeURIComponent(original.revisionId) + '/restore/execute',
      { method: 'POST', body: execution });
    assert.equal(stale.status, 409);
    assert.equal(stale.body.error.code, 'revision_conflict');
    const current = JSON.parse(await readFile(path.join(f.servicesRoot, serviceId, 'service.json'), 'utf8'));
    assert.equal(current.description, 'Changed after preview');
  } finally { await f.close(); }
});

test('config restore requires an eligible existing service', async () => {
  const f = await fixture();
  try {
    const missing = await f.request('/api/operator/v2/services/missing/config/backups');
    assert.equal(missing.status, 404);
    assert.ok((await stat(path.join(f.servicesRoot, serviceId))).isDirectory());
  } finally { await f.close(); }
});
