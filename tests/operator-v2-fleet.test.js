import test from 'node:test';
import assert from 'node:assert/strict';
import { readFile, writeFile, rm, appendFile, mkdtemp, mkdir, realpath } from 'node:fs/promises';
import path from 'node:path';
import os from 'node:os';
import { setTimeout as delay } from 'node:timers/promises';
import { once } from 'node:events';
import { createServer, request as httpRequest } from 'node:http';
import { createHash } from 'node:crypto';
import { exportJWK, generateKeyPair, SignJWT } from 'jose';
import { startApiServer } from '../dist/server/index.js';
import { getLifecycleState, resetLifecycleState } from '../dist/runtime/lifecycle/store.js';
import { readAuditEvents } from '../dist/runtime/audit/store.js';
import { operatorV2FleetBody, projectOperatorV2Recovery, buildOperatorV2FleetOperation } from '../dist/server/operator-v2-fleet.js';
import { makeTempServicesRoot, writeExecutableFixtureService, writeManifest, ensureTestSecretsBrokerReady } from './test-helpers.js';
import { ZipArchive } from './helpers/zip-fixture.mjs';
import { writeLocalOperatorAuthState, acknowledgeLocalOperatorFirstRun } from '../dist/runtime/auth/local-auth-store.js';
import { requestLocalTuiSession } from '../dist/runtime/auth/local-tui-session.js';
import { readPrivateJson, writePrivateJson } from '../dist/runtime/security/private-json.js';
import { guardedActionStatePath } from '../dist/runtime/operator/mcp-guarded-actions.js';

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
  assert.doesNotMatch(text, /DOCTOR_PRIVATE_CANARY|fixture-doctor\.mjs|stdout|stderr|command|serviceRoot/);
  const envelope = JSON.parse(text);
  assert.equal(envelope.contractVersion, 'service-lasso-operator.v2', text);
  return { status: response.status, data: envelope.data, error: envelope.error, headers: response.headers };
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

// FR-1/2 closes every public mutation input and FR-4 excludes arbitrary history fields.
test('fleet and recovery public DTOs admit finite inputs and omit private history', () => {
  const valid = { actionId: 'runtime_start_all', expectedRevision: 'runtime-123' };
  assert.deepEqual(operatorV2FleetBody(valid, false), valid);
  for (const body of [{ ...valid, serviceId: 'fake' }, { ...valid, actionId: 'restartAll' }, { actionId: 'runtime_start_all' }, null, []]) {
    assert.throws(() => operatorV2FleetBody(body, false), /required|invalid/);
  }
  const rows = projectOperatorV2Recovery({ events: [{ kind: 'doctor', at: '2026-12-07T00:00:00Z', ok: false, blocked: true,
    steps: [{ ok: false, command: 'DOCTOR_PRIVATE_CANARY', stdout: '/private/token', stderr: 'secret=password' }] }] });
  assert.deepEqual(rows, [{ kind: 'doctor', at: '2026-12-07T00:00:00.000Z', status: 'failed', phase: null, stepCount: 1, failedSteps: 1, blocked: true }]);
  const commented = projectOperatorV2Recovery({ events: [{ kind: 'restart', at: 'Mon, 07 Dec 2026 00:00:00 GMT (DOCTOR_PRIVATE_CANARY)', ok: true }] });
  assert.equal(commented[0].at, '2026-12-07T00:00:00.000Z');
  assert.doesNotMatch(JSON.stringify(commented), /DOCTOR_PRIVATE_CANARY/);
});

test('FR-1..5 real Core starts and stops the dependency ordered fleet, refuses stale approval and replays durable operations', async () => {
  resetLifecycleState();
  const { tempRoot, servicesRoot, workspaceRoot } = await makeTempServicesRoot('v2-fleet-real-');
  const restore = isolateRegistries(tempRoot);
  const orderFile = path.join(tempRoot, 'observed-order.txt');
  let runtime;
  try {
    // IDs deliberately sort opposite the dependency order.
    for (const [id, dependencies] of [['z-dependency', []], ['a-dependent', ['z-dependency']]]) {
      const { serviceRoot } = await writeExecutableFixtureService(servicesRoot, id, { depend_on: dependencies, autostart: false });
      await writeFile(path.join(serviceRoot, 'runtime/fixture-service.mjs'), `import {appendFileSync} from 'node:fs';\nappendFileSync(${JSON.stringify(orderFile)}, 'start:${id}\\n');\nconst timer=setInterval(()=>{},1000);\nfunction stop(){appendFileSync(${JSON.stringify(orderFile)},'stop:${id}\\n');clearInterval(timer);process.exit(0)}\nprocess.on('SIGTERM',stop);process.on('SIGINT',stop);\n`);
    }
    runtime = await startApiServer({ port: 0, servicesRoot, workspaceRoot, runtimeGenerationId: 'fleet-generation-one', autostart: false });
    const available = await accepted(runtime, 'runtime/availability');
    assert.equal(available.capabilities.find(row => row.id === 'runtime_start_all').availability.available, true);
    assert.equal(available.capabilities.find(row => row.id === 'runtime_stop_all').availability.available, false);
    assert.equal((await call(runtime, 'runtime/availability?unexpected=1')).status, 400);
    const hostileOrigin = await call(runtime, 'runtime/availability', undefined, { origin: 'https://attacker.invalid' });
    assert.equal(hostileOrigin.status, 403); assert.equal(hostileOrigin.error.code, 'permission_denied');
    const rebound = await new Promise((resolve, reject) => {
      const request = httpRequest(`${runtime.url}/api/operator/v2/runtime/availability`, { headers: { host: 'attacker.invalid' } }, response => {
        let text = ''; response.on('data', chunk => text += chunk); response.on('end', () => resolve({ status: response.statusCode, body: JSON.parse(text) }));
      });
      request.on('error', reject); request.end();
    });
    assert.equal(rebound.status, 403); assert.equal(rebound.body.contractVersion, 'service-lasso-operator.v2'); assert.equal(rebound.body.error.code, 'permission_denied');
    const preview = await accepted(runtime, 'runtime/preview', { actionId: 'runtime_start_all', expectedRevision: available.runtimeRevision });
    assert.equal(preview.scope, 'runtime'); assert.equal('serviceId' in preview, false);
    assert.deepEqual(preview.targets, ['z-dependency', 'a-dependent']); assert.equal(preview.confirmation.required, true);
    const request = execution(preview, 'fleet-first-start');
    assert.equal((await call(runtime, 'runtime/execute', { ...request, confirmationResponse: null })).status, 400);
    assert.equal((await call(runtime, 'runtime/execute', { ...request, confirmationResponse: 'confirm runtime-start-all wrong' })).status, 409);
    assert.equal((await call(runtime, 'runtime/execute', { ...request, planId: 'mcp-plan-wrong' })).status, 409);
    assert.equal(getLifecycleState('z-dependency').running, false);
    const staleScript = path.join(servicesRoot, 'a-dependent/runtime/fixture-service.mjs');
    const original = await readFile(staleScript, 'utf8');
    await appendFile(staleScript, '\n// changed after preview\n');
    assert.equal((await call(runtime, 'runtime/execute', request)).status, 409);
    assert.equal(getLifecycleState('a-dependent').running, false);
    await writeFile(staleScript, original);
    const acceptedStart = await accepted(runtime, 'runtime/execute', request);
    assert.equal(acceptedStart.kind, 'accepted'); assert.equal(acceptedStart.operation.scope, 'runtime');
    assert.equal('serviceId' in acceptedStart.operation, false);
    assert.deepEqual(acceptedStart.operation.targets, ['z-dependency', 'a-dependent']);
    const started = await waitOperation(runtime, acceptedStart.operation.operationId);
    const startClassification = {
      status: started.status,
      phase: ['completed', 'failed', 'cancelled', 'skipped', 'replayed', 'interrupted', 'guarded_result_reconciled', 'unknown_after_crash'].includes(started.phase) ? started.phase : 'other',
      outcome: ['succeeded', 'failed', 'cancelled', 'skipped', 'unknown_after_crash'].includes(started.outcome) ? started.outcome : 'other',
    };
    assert.equal(started.status, 'succeeded', JSON.stringify(startClassification)); assert.equal(started.cancellationSupported, false);
    for (let i = 0; i < 20 && !(await readFile(orderFile, 'utf8')).includes('start:a-dependent'); i++) await delay(50);
    assert.deepEqual((await readFile(orderFile, 'utf8')).trim().split('\n'), ['start:z-dependency', 'start:a-dependent']);
    assert.equal(getLifecycleState('z-dependency').running, true); assert.equal(getLifecycleState('a-dependent').running, true);
    const replay = await accepted(runtime, 'runtime/execute', request);
    assert.equal(replay.operation.operationId, started.operationId);
    assert.equal((await call(runtime, 'runtime/execute', { ...request, expectedRevision: 'changed-revision' })).error.code, 'idempotency_conflict');
    assert.equal((await call(runtime, 'runtime/execute', { ...request, actionId: 'runtime_stop_all' })).error.code, 'idempotency_conflict');
    assert.equal((await accepted(runtime, `operations/${started.operationId}/cancel`, {})).status, 'too_late');
    const stopAvailable = await accepted(runtime, 'runtime/availability');
    const stopPreview = await accepted(runtime, 'runtime/preview', { actionId: 'runtime_stop_all', expectedRevision: stopAvailable.runtimeRevision });
    assert.deepEqual(stopPreview.targets, ['a-dependent', 'z-dependency']);
    const stoppedAcceptance = await accepted(runtime, 'runtime/execute', execution(stopPreview, 'fleet-first-stop'));
    const stopped = await waitOperation(runtime, stoppedAcceptance.operation.operationId);
    assert.equal(stopped.status, 'succeeded'); assert.deepEqual(stopped.targets, ['a-dependent', 'z-dependency']);
    assert.equal(getLifecycleState('z-dependency').running, false); assert.equal(getLifecycleState('a-dependent').running, false);
    if (process.platform !== 'win32') assert.deepEqual((await readFile(orderFile, 'utf8')).trim().split('\n'), ['start:z-dependency', 'start:a-dependent', 'stop:a-dependent', 'stop:z-dependency']);
    await runtime.stop();
    runtime = await startApiServer({ port: 0, servicesRoot, workspaceRoot, runtimeGenerationId: 'fleet-generation-two', autostart: false });
    const readback = await accepted(runtime, `operations/${stopped.operationId}`);
    assert.equal(readback.operation.status, 'succeeded'); assert.deepEqual(readback.operation.targets, stopped.targets);
    assert.equal((await accepted(runtime, 'runtime/execute', request)).operation.operationId, started.operationId);
    assert.equal((await call(runtime, 'runtime/execute', { ...request, idempotencyKey: 'old-preview-new-key' })).status, 409);
    assert.equal((await call(runtime, 'runtime/preview', { actionId: 'runtime_start_all', expectedRevision: available.runtimeRevision })).status, 409);
    const denied = await call(runtime, 'runtime/availability', undefined, remoteViewer);
    assert.ok(denied.status >= 400 || denied.data.capabilities.every(row => row.availability.available === false));
    const audit = await readAuditEvents({ workspaceRoot: workspaceRoot });
    assert.ok(audit.events.some(row => row.action === 'mcp.operation.succeeded'));
  } finally {
    await runtime?.stop(); restore(); resetLifecycleState(); await rm(tempRoot, { recursive: true, force: true });
  }
});

test('FR-4 real confirmed doctor has durable redacted history and survives reconnect', async () => {
  resetLifecycleState();
  const { tempRoot, servicesRoot, workspaceRoot } = await makeTempServicesRoot('v2-recovery-real-');
  const restore = isolateRegistries(tempRoot);
  let runtime;
  try {
    const { serviceRoot } = await writeExecutableFixtureService(servicesRoot, 'recovery-fixture', { autostart: false,
      doctor: { enabled: true, steps: [{ name: 'Check', command: process.execPath, args: ['runtime/fixture-doctor.mjs'] }] } });
    const countFile = path.join(tempRoot, 'doctor-count');
    await writeFile(path.join(serviceRoot, 'runtime/fixture-doctor.mjs'), `import {appendFileSync} from 'node:fs';appendFileSync(${JSON.stringify(countFile)},'ran\\n');console.log('DOCTOR_PRIVATE_CANARY');`);
    runtime = await startApiServer({ port: 0, servicesRoot, workspaceRoot, runtimeGenerationId: 'doctor-one', autostart: false });
    const recovery = await accepted(runtime, 'services/recovery-fixture/recovery');
    assert.equal(recovery.doctor.availability.available, true); assert.deepEqual(recovery.history.rows, []);
    const preview = await accepted(runtime, 'services/recovery-fixture/preview', { actionId: 'service_recovery_doctor', definitionRevision: recovery.definitionRevision, expectedRevision: recovery.doctor.expectedRevision });
    const { actionId: _, ...request } = execution(preview, 'doctor-one-run');
    assert.equal((await call(runtime, 'services/recovery-fixture/execute', { ...request, confirmationResponse: 'confirm service-recovery-doctor wrong' })).status, 409);
    const acceptance = await accepted(runtime, 'services/recovery-fixture/execute', request);
    assert.equal((await waitOperation(runtime, acceptance.operation.operationId)).status, 'succeeded');
    assert.equal((await readFile(countFile, 'utf8')), 'ran\n');
    const observed = await accepted(runtime, 'services/recovery-fixture/recovery');
    assert.equal(observed.history.rows[0].kind, 'doctor'); assert.equal(observed.history.rows[0].stepCount, 1);
    const replay = await accepted(runtime, 'services/recovery-fixture/execute', request);
    assert.equal(replay.operation.operationId, acceptance.operation.operationId);
    assert.equal((await readFile(countFile, 'utf8')), 'ran\n');
    assert.ok((await call(runtime, 'services/recovery-fixture/recovery', undefined, remoteViewer)).status >= 400);
    await writeFile(path.join(serviceRoot, 'runtime/fixture-doctor.mjs'), "console.error('DOCTOR_PRIVATE_CANARY');process.exit(7);");
    const failedPreview = await accepted(runtime, 'services/recovery-fixture/preview', { actionId: 'service_recovery_doctor', definitionRevision: recovery.definitionRevision, expectedRevision: recovery.doctor.expectedRevision });
    const { actionId: failedAction, ...failedRequest } = execution(failedPreview, 'doctor-failed-run');
    const failed = await accepted(runtime, 'services/recovery-fixture/execute', failedRequest);
    assert.equal((await waitOperation(runtime, failed.operation.operationId)).status, 'failed');
    assert.equal((await accepted(runtime, 'services/recovery-fixture/recovery')).history.rows[0].status, 'failed');
    await runtime.stop();
    runtime = await startApiServer({ port: 0, servicesRoot, workspaceRoot, runtimeGenerationId: 'doctor-two', autostart: false });
    assert.equal((await accepted(runtime, 'services/recovery-fixture/recovery')).history.rows[0].status, 'failed');
    assert.equal((await accepted(runtime, `operations/${acceptance.operation.operationId}`)).operation.status, 'succeeded');
    assert.equal((await accepted(runtime, 'services/recovery-fixture/execute', request)).operation.operationId, acceptance.operation.operationId);
    assert.equal((await call(runtime, 'services/recovery-fixture/execute', { ...request, idempotencyKey: 'doctor-old-preview-new-key' })).status, 409);
    await writeFile(path.join(serviceRoot, '.state/recovery.json'), JSON.stringify({ serviceId: 'recovery-fixture', updatedAt: '2026-12-07T00:00:00Z', events: 'invalid' }));
    assert.equal((await call(runtime, 'services/recovery-fixture/recovery')).status, 503);
    await writeFile(path.join(serviceRoot, '.state/recovery.json'), '{broken');
    assert.equal((await call(runtime, 'services/recovery-fixture/recovery')).status, 503);
  } finally {
    await runtime?.stop(); restore(); resetLifecycleState(); await rm(tempRoot, { recursive: true, force: true });
  }
});


test('FR-2 runtime crash readback has an explicit scope and preserves empty and ordered targets', () => {
  const input = { operationId: 'mcp-operation-test', action: 'runtime_stop_all', targetIds: [], status: 'unknown_after_crash',
    phase: 'unknown_after_crash', outcome: 'unknown_after_crash', correlationId: 'correlation', createdAt: 'at', updatedAt: 'at', expiresAt: 'later', cancellationSupported: false };
  assert.deepEqual(buildOperatorV2FleetOperation(input), { scope: 'runtime', operationId: input.operationId, actionId: input.action,
    targets: [], status: input.status, phase: input.phase, outcome: input.outcome, correlationId: input.correlationId,
    createdAt: input.createdAt, updatedAt: input.updatedAt, expiresAt: input.expiresAt, cancellationSupported: false });
  assert.deepEqual(buildOperatorV2FleetOperation({ ...input, targetIds: ['z-parent', 'a-child'] }).targets, ['z-parent', 'a-child']);
  const service = buildOperatorV2FleetOperation({ ...input, action: 'service_stop', targetIds: ['service'] });
  assert.equal(service.serviceId, 'service'); assert.equal('scope' in service, false);
});

test('FR-1/2 OAuth profile, actor, client, confirmation and expiry boundaries deny side effects', async () => {
  resetLifecycleState();
  // Keep the OAuth fixture's filesystem identity independent of auth fixture data.
  const tempRoot = await realpath(await mkdtemp(path.join(os.tmpdir(), 'v2-fleet-oauth-')));
  const servicesRoot = path.join(tempRoot, 'services');
  const workspaceRoot = path.join(tempRoot, 'workspace');
  await mkdir(servicesRoot);
  await mkdir(workspaceRoot);
  const restore = isolateRegistries(tempRoot);
  const { privateKey, publicKey } = await generateKeyPair('RS256');
  const jwk = { ...await exportJWK(publicKey), kid: 'fleet-key', alg: 'RS256', use: 'sig' };
  const jwks = createServer((_request, response) => { response.setHeader('content-type', 'application/json'); response.end(JSON.stringify({ keys: [jwk] })); });
  jwks.listen(0, '127.0.0.1'); await once(jwks, 'listening');
  let runtime;
  try {
    await writeExecutableFixtureService(servicesRoot, 'oauth-fleet', { autostart: false,
      doctor: { enabled: true, steps: [{ name: 'Check', command: process.execPath, args: ['-e', 'process.exit(0)'] }] } });
    const env = { SERVICE_LASSO_MCP_MODE: 'guarded', SERVICE_LASSO_MCP_OAUTH_ISSUER: 'https://fleet.example',
      SERVICE_LASSO_MCP_OAUTH_JWKS_URI: `http://127.0.0.1:${jwks.address().port}/jwks`, SERVICE_LASSO_MCP_RESOURCE_URI: 'https://fleet.example/api/mcp', SERVICE_LASSO_MCP_OAUTH_AUDIENCE: 'fleet-fixture' };
    runtime = await startApiServer({ port: 0, servicesRoot, workspaceRoot, autostart: false, mcpHttpIdentity: { env } });
    const adminScopes = 'service-lasso:read service-lasso:logs:read service-lasso:lifecycle:write service-lasso:config:write service-lasso:update:write service-lasso:runtime:admin';
    const token = async (scope, actor = 'fleet-owner', client = 'fleet-client') => ({ authorization: 'Bearer ' + await new SignJWT({ client_id: client, scope }).setProtectedHeader({ alg: 'RS256', kid: 'fleet-key' })
      .setIssuer(env.SERVICE_LASSO_MCP_OAUTH_ISSUER).setAudience(env.SERVICE_LASSO_MCP_OAUTH_AUDIENCE).setSubject(actor).setIssuedAt().setExpirationTime('5m').sign(privateKey) });
    const badCredential = await call(runtime, 'runtime/availability', undefined, { authorization: 'Bearer invalid-credential' });
    assert.equal(badCredential.status, 401); assert.equal(badCredential.error.code, 'authentication_required');
    assert.match(badCredential.headers.get('www-authenticate'), /^Bearer /);
    const observer = await token('service-lasso:read');
    const operator = await token('service-lasso:read service-lasso:lifecycle:write');
    const admin = await token(adminScopes);
    const denied = await accepted(runtime, 'runtime/availability', undefined, observer);
    assert.ok(denied.capabilities.every(row => row.availability.reasonCode === 'permission_denied'));
    assert.equal((await call(runtime, 'runtime/preview', { actionId: 'runtime_start_all', expectedRevision: denied.runtimeRevision }, observer)).status, 403);
    assert.ok((await accepted(runtime, 'runtime/availability', undefined, operator)).capabilities.every(row => row.availability.reasonCode === 'permission_denied'));
    assert.equal((await call(runtime, 'services/oauth-fleet/recovery', undefined, operator)).status, 403);
    const availability = await accepted(runtime, 'runtime/availability', undefined, admin);
    assert.equal(availability.capabilities[0].availability.available, true);
    const preview = await accepted(runtime, 'runtime/preview', { actionId: 'runtime_start_all', expectedRevision: availability.runtimeRevision }, admin);
    const request = execution(preview, 'oauth-fleet-key');
    assert.equal((await call(runtime, 'runtime/execute', request, await token(adminScopes, 'another-actor'))).status, 409);
    assert.equal((await call(runtime, 'runtime/execute', request, await token(adminScopes, 'fleet-owner', 'another-client'))).status, 409);
    const statePath = guardedActionStatePath(workspaceRoot);
    const state = await readPrivateJson(workspaceRoot, statePath);
    state.confirmations.find(row => row.id === request.confirmationId).expiresAt = '2000-01-01T00:00:00.000Z';
    await writePrivateJson(workspaceRoot, statePath, state);
    assert.equal((await call(runtime, 'runtime/execute', request, admin)).status, 409);
    assert.equal(getLifecycleState('oauth-fleet').running, false);
    const spoofed = await accepted(runtime, 'runtime/availability', undefined, { ...observer, 'x-service-lasso-admin-token': 'spoofed-admin' });
    assert.ok(spoofed.capabilities.every(row => row.availability.reasonCode === 'permission_denied'));
    assert.equal((await call(runtime, 'runtime/preview', { actionId: 'runtime_start_all', expectedRevision: spoofed.runtimeRevision }, { ...observer, 'x-service-lasso-admin-token': 'spoofed-admin' })).status, 403);
    env.SERVICE_LASSO_MCP_MODE = 'read-only';
    const diagnosticObserver = await token('service-lasso:read service-lasso:logs:read');
    const readOnlyRecovery = await accepted(runtime, 'services/oauth-fleet/recovery', undefined, diagnosticObserver);
    assert.equal(readOnlyRecovery.doctor.availability.reasonCode, 'permission_denied');
    assert.deepEqual(readOnlyRecovery.history.rows, []);
    assert.equal((await call(runtime, 'services/oauth-fleet/preview', { actionId: 'service_recovery_doctor', definitionRevision: readOnlyRecovery.definitionRevision, expectedRevision: readOnlyRecovery.definitionRevision }, admin)).status, 403);
    env.SERVICE_LASSO_MCP_MODE = 'guarded';
    env.SERVICE_LASSO_MCP_RATE_LIMIT_PER_ACTOR = '1';
    const limitedReader = await token('service-lasso:read', 'rate-bound-actor', 'rate-bound-client');
    await accepted(runtime, 'runtime/availability', undefined, limitedReader);
    const limited = await call(runtime, 'runtime/availability', undefined, limitedReader);
    assert.equal(limited.status, 429); assert.equal(limited.error.code, 'limit_exceeded');
    assert.equal(limited.error.retryability, 'read_retry');
    assert.match(limited.headers.get('retry-after'), /^[1-9][0-9]*$/);
    const audit = await readAuditEvents({ workspaceRoot: workspaceRoot });
    assert.ok(audit.events.some(row => row.action === 'mcp.action.denied'));
    assert.ok(!audit.events.some(row => row.action === 'mcp.operation.started'));
  } finally {
    await runtime?.stop(); const closed = once(jwks, 'close'); jwks.close(); jwks.closeAllConnections?.(); await closed;
    restore(); resetLifecycleState(); await rm(tempRoot, { recursive: true, force: true });
  }
});


test('FR-1 automatic OS-private local session admits confirmed fleet work and rejects forwarded reuse', { skip: process.platform !== 'linux' }, async () => {
  resetLifecycleState();
  const { tempRoot, servicesRoot, workspaceRoot } = await makeTempServicesRoot('v2-fleet-private-session-');
  const restore = isolateRegistries(tempRoot);
  let runtime;
  try {
    await writeExecutableFixtureService(servicesRoot, 'private-session-service', { autostart: false });
    runtime = await startApiServer({ port: 0, servicesRoot, workspaceRoot, autostart: false });
    const binding = { workspaceRoot, servicesRoot, generationId: runtime.generationId, origin: new URL(runtime.url).origin };
    await assert.rejects(requestLocalTuiSession(binding));
    await ensureTestSecretsBrokerReady(workspaceRoot);
    await writeLocalOperatorAuthState(workspaceRoot, { token: 'fixture-owner-token-never-transferred', password: 'fixture-owner-password', credentialsAcknowledged: false });
    await assert.rejects(requestLocalTuiSession(binding));
    await acknowledgeLocalOperatorFirstRun(workspaceRoot);
    const token = await requestLocalTuiSession(binding);
    assert.notEqual(token, 'fixture-owner-token-never-transferred');
    const headers = { authorization: `Bearer ${token}` };
    const availability = await accepted(runtime, 'runtime/availability', undefined, headers);
    assert.equal(availability.capabilities[0].availability.available, true);
    const preview = await accepted(runtime, 'runtime/preview', { actionId: 'runtime_start_all', expectedRevision: availability.runtimeRevision }, headers);
    const denied = await call(runtime, 'runtime/execute', execution(preview, 'private-session-start'), { ...headers, forwarded: 'for=192.0.2.1' });
    assert.ok(denied.status >= 400);
    assert.equal(getLifecycleState('private-session-service').running, false);
    const acceptance = await accepted(runtime, 'runtime/execute', execution(preview, 'private-session-start'), headers);
    assert.equal((await waitOperation(runtime, acceptance.operation.operationId, headers)).status, 'succeeded');
    const stopAvailability = await accepted(runtime, 'runtime/availability', undefined, headers);
    const stopPreview = await accepted(runtime, 'runtime/preview', { actionId: 'runtime_stop_all', expectedRevision: stopAvailability.runtimeRevision }, headers);
    const stopped = await accepted(runtime, 'runtime/execute', execution(stopPreview, 'private-session-stop'), headers);
    assert.equal((await waitOperation(runtime, stopped.operation.operationId, headers)).status, 'succeeded');
    assert.equal(getLifecycleState('private-session-service').running, false);
  } finally { await runtime?.stop(); restore(); resetLifecycleState(); await rm(tempRoot, { recursive: true, force: true }); }
});

test('#2100 service_reload is available only for a declared running action and executes as a confirmed durable operation', async () => {
  resetLifecycleState();
  const { tempRoot, servicesRoot, workspaceRoot } = await makeTempServicesRoot('v2-reload-real-');
  const restore = isolateRegistries(tempRoot);
  const proofFile = path.join(tempRoot, 'reload-proof.txt');
  let runtime;
  try {
    const { serviceRoot } = await writeExecutableFixtureService(servicesRoot, 'reload-fixture', {
      autostart: false,
      actions: {
        reload: {
          mode: 'command',
          command: process.execPath,
          args: ['runtime/reload-action.mjs'],
          requiredState: 'running',
          requiresConfirmation: true,
          timeoutSeconds: 5,
        },
      },
    });
    const reloadScript = path.join(serviceRoot, 'runtime/reload-action.mjs');
    await writeFile(reloadScript, `import { appendFileSync } from 'node:fs';\nappendFileSync(${JSON.stringify(proofFile)}, 'reload\\n');\n`);
    await writeExecutableFixtureService(servicesRoot, 'plain-fixture', { autostart: false });
    runtime = await startApiServer({ port: 0, servicesRoot, workspaceRoot, runtimeGenerationId: 'reload-generation', autostart: false });

    const stopped = await accepted(runtime, 'services/reload-fixture/lifecycle-availability');
    assert.deepEqual(stopped.capabilities.find(row => row.id === 'service_reload').availability,
      { supported: true, available: false, reasonCode: 'dependency_blocked' });
    assert.equal(stopped.mutationBindings.find(row => row.actionId === 'service_reload').expectedRevision, null);
    const undeclared = await accepted(runtime, 'services/plain-fixture/lifecycle-availability');
    assert.deepEqual(undeclared.capabilities.find(row => row.id === 'service_reload').availability,
      { supported: true, available: false, reasonCode: 'dependency_blocked' });

    const startPreview = await accepted(runtime, 'services/reload-fixture/preview', {
      actionId: 'service_start', definitionRevision: stopped.definitionRevision, expectedRevision: stopped.definitionRevision,
    });
    const startAcceptance = await accepted(runtime, 'services/reload-fixture/execute', execution(startPreview, 'reload-fixture-start'));
    assert.equal((await waitOperation(runtime, startAcceptance.operation.operationId)).status, 'succeeded');

    const running = await accepted(runtime, 'services/reload-fixture/lifecycle-availability');
    assert.deepEqual(running.capabilities.find(row => row.id === 'service_reload').availability,
      { supported: true, available: true, reasonCode: null });
    assert.equal(running.mutationBindings.find(row => row.actionId === 'service_reload').expectedRevision, running.definitionRevision);
    const preview = await accepted(runtime, 'services/reload-fixture/preview', {
      actionId: 'service_reload', definitionRevision: running.definitionRevision, expectedRevision: running.definitionRevision,
    });
    assert.equal(preview.actionId, 'service_reload');
    assert.equal(preview.confirmation.required, true);
    assert.deepEqual(preview.effects, ['reload_runtime']);
    const request = execution(preview, 'reload-fixture-success');
    assert.equal((await call(runtime, 'services/reload-fixture/execute', {
      planId: request.planId, idempotencyKey: 'reload-fixture-no-confirmation', expectedRevision: request.expectedRevision,
      confirmationId: null, confirmationResponse: null,
    })).status, 409);
    assert.equal(await readFile(proofFile, 'utf8').catch(() => ''), '');
    const acceptance = await accepted(runtime, 'services/reload-fixture/execute', request);
    const completed = await waitOperation(runtime, acceptance.operation.operationId);
    assert.equal(completed.status, 'succeeded');
    assert.equal(completed.actionId, 'service_reload');
    assert.equal(await readFile(proofFile, 'utf8'), 'reload\n');
    assert.equal(getLifecycleState('reload-fixture').lastAction, 'reload');
    assert.equal(getLifecycleState('reload-fixture').actionHistory.at(-1), 'reload');
    const replay = await accepted(runtime, 'services/reload-fixture/execute', request);
    assert.equal(replay.operation.operationId, acceptance.operation.operationId);
    assert.equal(await readFile(proofFile, 'utf8'), 'reload\n');

    await writeFile(reloadScript, 'process.exit(7);\n');
    const failedPreview = await accepted(runtime, 'services/reload-fixture/preview', {
      actionId: 'service_reload', definitionRevision: running.definitionRevision, expectedRevision: running.definitionRevision,
    });
    const failedAcceptance = await accepted(runtime, 'services/reload-fixture/execute', execution(failedPreview, 'reload-fixture-failure'));
    const failed = await waitOperation(runtime, failedAcceptance.operation.operationId);
    assert.equal(failed.status, 'failed');
    assert.equal(failed.outcome, 'failed');
    assert.equal(getLifecycleState('reload-fixture').lastAction, 'reload');
    assert.equal(getLifecycleState('reload-fixture').actionHistory.filter(action => action === 'reload').length, 2);
  } finally {
    await runtime?.stop(); restore(); resetLifecycleState(); await rm(tempRoot, { recursive: true, force: true });
  }
});

test('#2109 v2 lifecycle start works alongside a supported service_reload capability', async () => {
  resetLifecycleState();
  const { tempRoot, servicesRoot, workspaceRoot } = await makeTempServicesRoot('v2-start-compat-');
  const restore = isolateRegistries(tempRoot);
  let runtime;
  try {
    await writeExecutableFixtureService(servicesRoot, 'start-compat', {
      autostart: false,
      actions: {
        reload: {
          mode: 'command',
          command: process.execPath,
          args: ['runtime/reload-action.mjs'],
          requiredState: 'running',
          requiresConfirmation: true,
          timeoutSeconds: 5,
        },
      },
    });
    runtime = await startApiServer({ port: 0, servicesRoot, workspaceRoot, runtimeGenerationId: 'start-compat-generation', autostart: false });
    const availability = await accepted(runtime, 'services/start-compat/lifecycle-availability');
    assert.equal(availability.capabilities.length, 8);
    assert.deepEqual(availability.capabilities.find(row => row.id === 'service_reload').availability,
      { supported: true, available: false, reasonCode: 'dependency_blocked' });
    const start = availability.capabilities.find(row => row.id === 'service_start');
    assert.equal(start.availability.available, true);
    const preview = await accepted(runtime, 'services/start-compat/preview', {
      actionId: 'service_start', definitionRevision: availability.definitionRevision, expectedRevision: availability.definitionRevision,
    });
    assert.equal(preview.actionId, 'service_start');
    assert.equal(preview.confirmation.required, true);
    const request = execution(preview, 'start-compat-with-supported-reload');
    const acceptance = await accepted(runtime, 'services/start-compat/execute', request);
    const completed = await waitOperation(runtime, acceptance.operation.operationId);
    assert.equal(completed.status, 'succeeded');
    assert.equal(completed.actionId, 'service_start');
    assert.equal(getLifecycleState('start-compat').running, true);
    const running = await accepted(runtime, 'services/start-compat/lifecycle-availability');
    assert.deepEqual(running.capabilities.find(row => row.id === 'service_reload').availability,
      { supported: true, available: true, reasonCode: null });
    assert.equal(running.mutationBindings.find(row => row.actionId === 'service_reload').expectedRevision, running.definitionRevision);
  } finally {
    await runtime?.stop(); restore(); resetLifecycleState(); await rm(tempRoot, { recursive: true, force: true });
  }
});

test('#2109 cancel of an in-flight guarded operation is acknowledged while its execute is held', async () => {
  resetLifecycleState();
  const { tempRoot, servicesRoot, workspaceRoot } = await makeTempServicesRoot('v2-cancel-in-flight-');
  const restore = isolateRegistries(tempRoot);
  const previousTestHooks = process.env.SERVICE_LASSO_ENABLE_TEST_HOOKS;
  process.env.SERVICE_LASSO_ENABLE_TEST_HOOKS = '1';
  let runtime;
  let releaseServer;
  const held = [];
  let claimReachedResolve;
  const claimReached = new Promise(resolve => { claimReachedResolve = resolve; });
  let releaseClaimResolve;
  const claimGate = new Promise(resolve => { releaseClaimResolve = resolve; });
  try {
    const zip = new ZipArchive();
    zip.addFile('runtime/cancel-fixture.mjs', Buffer.from('process.exit(0);\n', 'utf8'));
    const archive = zip.toBuffer();
    const digest = 'sha256:' + createHash('sha256').update(archive).digest('hex');
    releaseServer = createServer((request, response) => {
      const url = new URL(request.url ?? '/', 'http://127.0.0.1');
      if (url.pathname === '/repos/service-lasso/cancel-fixture/releases/latest') {
        const base = `http://127.0.0.1:${releaseServer.address().port}`;
        response.writeHead(200, { 'content-type': 'application/json' }).end(JSON.stringify({
          tag_name: '2026.12.3-test',
          assets: [{ name: 'cancel-fixture.zip', browser_download_url: `${base}/downloads/cancel-fixture.zip`, size: archive.length, digest }],
        }));
        return;
      }
      if (url.pathname === '/downloads/cancel-fixture.zip') {
        held.push(response);
        return;
      }
      response.writeHead(404).end();
    });
    await new Promise(resolve => releaseServer.listen(0, '127.0.0.1', resolve));
    const base = `http://127.0.0.1:${releaseServer.address().port}`;
    await writeManifest(servicesRoot, 'cancel-in-flight', {
      id: 'cancel-in-flight', name: 'Cancel In Flight', description: 'Held update download for cancellation.',
      version: '2026.12.2-test',
      artifact: {
        kind: 'archive',
        source: { type: 'github-release', repo: 'service-lasso/cancel-fixture', tag: '2026.12.2-test', api_base_url: base },
        platforms: { default: { assetName: 'cancel-fixture.zip', archiveType: 'zip', command: 'node', args: ['runtime/cancel-fixture.mjs'] } },
      },
      updates: { enabled: true, mode: 'notify', track: 'latest' },
    });
    let operationId = null;
    runtime = await startApiServer({
      port: 0, servicesRoot, workspaceRoot, runtimeGenerationId: 'cancel-in-flight-generation', autostart: false,
      mcpPolicyTestHooks: {
        afterDurableClaim: async operation => {
          operationId = operation.operationId;
          claimReachedResolve();
          await claimGate;
        },
      },
    });
    const availability = await accepted(runtime, 'services/cancel-in-flight/lifecycle-availability');
    const preview = await accepted(runtime, 'services/cancel-in-flight/preview', {
      actionId: 'update_download', definitionRevision: availability.definitionRevision, expectedRevision: availability.definitionRevision,
    });
    assert.equal(preview.confirmation.required, true);
    const executionRequest = call(runtime, 'services/cancel-in-flight/execute', execution(preview, 'cancel-in-flight-download'));
    await Promise.race([
      claimReached,
      delay(5_000).then(() => { throw new Error('guarded execute never reached its durable claim'); }),
    ]);
    // The execute request is still held inside the coordinated mutation route.
    const cancellation = await Promise.race([
      call(runtime, `operations/${operationId}/cancel`, {}),
      delay(6_000).then(() => { throw new Error('cancel was blocked behind the in-flight execute'); }),
    ]);
    assert.equal(cancellation.status, 200, JSON.stringify({ status: cancellation.status, error: cancellation.error }));
    assert.equal(cancellation.data.operationId, operationId);
    assert.equal(cancellation.data.status, 'requested');
    releaseClaimResolve();
    const acceptance = await executionRequest;
    assert.equal(acceptance.status, 200, JSON.stringify({ status: acceptance.status, error: acceptance.error }));
    const cancelled = await waitOperation(runtime, operationId);
    assert.equal(cancelled.status, 'cancelled');
    assert.equal(cancelled.outcome, 'cancelled');
    assert.equal(cancelled.cancellationSupported, true);
  } finally {
    releaseClaimResolve();
    for (const response of held) {
      try { response.destroy(); } catch { /* already settled */ }
    }
    await runtime?.stop().catch(() => undefined);
    if (releaseServer) await new Promise(resolve => releaseServer.close(resolve));
    if (previousTestHooks === undefined) delete process.env.SERVICE_LASSO_ENABLE_TEST_HOOKS;
    else process.env.SERVICE_LASSO_ENABLE_TEST_HOOKS = previousTestHooks;
    restore(); resetLifecycleState(); await rm(tempRoot, { recursive: true, force: true });
  }
});
