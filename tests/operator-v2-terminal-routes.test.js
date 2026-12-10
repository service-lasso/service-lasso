import test from 'node:test';
import assert from 'node:assert/strict';
import { mkdir, writeFile, rm } from 'node:fs/promises';
import path from 'node:path';
import { once } from 'node:events';
import { createServer, request as httpRequest } from 'node:http';
import { exportJWK, generateKeyPair, SignJWT } from 'jose';
import { startApiServer } from '../dist/server/index.js';
import { getLifecycleState, resetLifecycleState } from '../dist/runtime/lifecycle/store.js';
import { makeTempServicesRoot, ensureTestSecretsBrokerReady } from './test-helpers.js';
import { writeLocalOperatorAuthState, acknowledgeLocalOperatorFirstRun } from '../dist/runtime/auth/local-auth-store.js';
import { requestLocalTuiSession } from '../dist/runtime/auth/local-tui-session.js';

function isolate(root) {
  const previous = new Map();
  for (const [key, name] of [['SERVICE_LASSO_INSTANCE_REGISTRY_PATH', 'instances.json'], ['SERVICE_LASSO_HOST_PORT_REGISTRY_PATH', 'ports.json']]) {
    previous.set(key, process.env[key]); process.env[key] = path.join(root, name);
  }
  return () => { for (const [key, value] of previous) { if (value === undefined) delete process.env[key]; else process.env[key] = value; } };
}
async function fixture() {
  resetLifecycleState();
  const root = await makeTempServicesRoot('operator-terminal-http-');
  const serviceRoot = path.join(root.servicesRoot, 'terminal-fixture');
  await mkdir(serviceRoot);
  const manifestPath = path.join(serviceRoot, 'service.json');
  const manifest = { id: 'terminal-fixture', name: 'Terminal HTTP fixture', description: 'Owned stopped service for actual v2 admission.', version: '0.1.0', enabled: true, autostart: false,
    executable: process.execPath, args: ['-e', 'process.exit(0)'], terminal: { enabled: true, rows: 32, cols: 120 } };
  await writeFile(manifestPath, JSON.stringify(manifest));
  return { ...root, manifest, manifestPath, restore: isolate(root.tempRoot) };
}
async function call(runtime, suffix = '', { rawBody, body, headers = {}, method } = {}) {
  const response = await fetch(`${runtime.url}/api/operator/v2/services/terminal-fixture/terminal${suffix}`, {
    method: method ?? (body !== undefined || rawBody !== undefined ? 'POST' : 'GET'),
    ...(body === undefined && rawBody === undefined ? {} : { body: rawBody ?? JSON.stringify(body) }),
    headers: { 'content-type': 'application/json', ...headers },
  });
  const text = await response.text();
  assert.doesNotMatch(text, /PRIVATE_CANARY|serviceRoot|workspaceRoot|childPid|command|controllerToken/);
  const envelope = JSON.parse(text);
  assert.equal(envelope.contractVersion, 'service-lasso-operator.v2');
  return { status: response.status, headers: response.headers, data: envelope.data, error: envelope.error };
}

test('TR-1/3 real Core metadata reflects configured/stopped/unsupported and closes all request grammars', async () => {
  const f = await fixture(); let runtime;
  try {
    runtime = await startApiServer({ port: 0, servicesRoot: f.servicesRoot, workspaceRoot: f.workspaceRoot, autostart: false });
    const metadata = await call(runtime);
    assert.equal(metadata.status, 200); assert.equal(metadata.data.serviceId, f.manifest.id);
    assert.deepEqual(metadata.data.availability, { supported: true, available: false, reasonCode: 'dependency_blocked' });
    assert.equal(metadata.data.sessionId, null); assert.equal(metadata.data.readOnly, true); assert.equal(metadata.data.inputAllowed, false);
    assert.equal(metadata.headers.get('cache-control'), 'no-store');
    const cases = [
      ['/attach', { rawBody: '{"a":1,"a":2}' }, 400, 'invalid_request'],
      ['/attach', { rawBody: '{"a":1,"\\u0061":2}' }, 400, 'invalid_request'],
      ['/attach', { rawBody: '{"unknown":"' + 'x'.repeat(65536) + '"}' }, 400, 'limit_exceeded'],
      ['/attach?after=0', { body: {} }, 400, 'invalid_request'],
      ['?unknown=1', {}, 400, 'invalid_request'],
      ['/output?after=01', {}, 400, 'invalid_request'],
      ['/output?after=1&after=2', {}, 400, 'invalid_request'],
      ['/input', { body: { dataBase64: 'Zh==' } }, 400, 'invalid_request'],
      ['/resize', { body: { rows: 0, cols: 120 } }, 400, 'invalid_request'],
      ['/attach', { body: { actorId: 'injected' } }, 400, 'invalid_request'],
      ['/attach', { body: {} }, 422, 'dependency_blocked'],
    ];
    for (const [suffix, options, status, code] of cases) {
      const result = await call(runtime, suffix, options);
      assert.equal(result.status, status, suffix); assert.equal(result.error.code, code, suffix);
    }
    assert.equal(getLifecycleState(f.manifest.id).running, false);
    f.manifest.terminal.enabled = false; await writeFile(f.manifestPath, JSON.stringify(f.manifest));
    assert.deepEqual((await call(runtime)).data.availability, { supported: false, available: false, reasonCode: 'unsupported_capability' });
    assert.equal((await call(runtime, '/output?after=0')).error.code, 'unsupported_capability');
  } finally { await runtime?.stop(); f.restore(); resetLifecycleState(); await rm(f.tempRoot, { recursive: true, force: true }); }
});

test('TR-1/3 real OAuth terminal admission preserves read-only, actor privilege, Host/Origin and backoff', async () => {
  const f = await fixture(); let runtime;
  const { privateKey, publicKey } = await generateKeyPair('RS256');
  const jwk = { ...await exportJWK(publicKey), kid: 'terminal-key', alg: 'RS256', use: 'sig' };
  const jwks = createServer((_request, response) => { response.setHeader('content-type', 'application/json'); response.end(JSON.stringify({ keys: [jwk] })); });
  jwks.listen(0, '127.0.0.1'); await once(jwks, 'listening');
  const env = { SERVICE_LASSO_MCP_MODE: 'guarded', SERVICE_LASSO_MCP_OAUTH_ISSUER: 'https://terminal.example',
    SERVICE_LASSO_MCP_OAUTH_JWKS_URI: `http://127.0.0.1:${jwks.address().port}/jwks`, SERVICE_LASSO_MCP_RESOURCE_URI: 'https://terminal.example/api/mcp', SERVICE_LASSO_MCP_OAUTH_AUDIENCE: 'terminal-fixture' };
  const token = async (scope, actor = 'terminal-operator', client = 'terminal-client') => ({ authorization: 'Bearer ' + await new SignJWT({ scope, client_id: client })
    .setProtectedHeader({ alg: 'RS256', kid: 'terminal-key' }).setIssuer(env.SERVICE_LASSO_MCP_OAUTH_ISSUER).setAudience(env.SERVICE_LASSO_MCP_OAUTH_AUDIENCE)
    .setSubject(actor).setIssuedAt().setExpirationTime('5m').sign(privateKey) });
  try {
    runtime = await startApiServer({ port: 0, servicesRoot: f.servicesRoot, workspaceRoot: f.workspaceRoot, autostart: false, mcpHttpIdentity: { env } });
    const invalid = await call(runtime, '', { headers: { authorization: 'Bearer PRIVATE_CANARY' } });
    assert.equal(invalid.status, 401); assert.equal(invalid.error.code, 'authentication_required'); assert.match(invalid.headers.get('www-authenticate'), /^Bearer /);
    const reader = await token('service-lasso:read service-lasso:logs:read');
    const missingLogs = await call(runtime, '', { headers: await token('service-lasso:read') });
    assert.equal(missingLogs.status, 403); assert.equal(missingLogs.error.code, 'permission_denied');
    assert.equal((await call(runtime, '', { headers: reader })).status, 200);
    assert.equal((await call(runtime, '/input/preview', { body: {}, headers: reader })).error.code, 'permission_denied');
    assert.equal((await call(runtime, '/input/preview', { body: {}, headers: { ...reader, 'x-service-lasso-admin-token': 'spoofed-local-admin' } })).error.code, 'permission_denied');
    const operator = await token('service-lasso:read service-lasso:logs:read service-lasso:lifecycle:write');
    assert.equal((await call(runtime, '', { headers: operator })).status, 200);
    assert.equal((await call(runtime, '', { headers: { ...reader, origin: 'https://attacker.invalid' } })).error.code, 'permission_denied');
    const hostileHost = await new Promise((resolve, reject) => {
      const request = httpRequest(`${runtime.url}/api/operator/v2/services/terminal-fixture/terminal`, { headers: { ...reader, host: 'attacker.invalid' } }, response => {
        let raw = ''; response.on('data', chunk => raw += chunk); response.on('end', () => resolve({ status: response.statusCode, body: JSON.parse(raw) }));
      }); request.on('error', reject); request.end();
    });
    assert.equal(hostileHost.status, 403); assert.equal(hostileHost.body.error.code, 'permission_denied');
    env.SERVICE_LASSO_MCP_MODE = 'read-only';
    assert.equal((await call(runtime, '', { headers: operator })).status, 200);
    assert.equal((await call(runtime, '/input/enable', { body: {}, headers: operator })).error.code, 'permission_denied');
    env.SERVICE_LASSO_MCP_MODE = 'guarded'; env.SERVICE_LASSO_MCP_RATE_LIMIT_PER_ACTOR = '1';
    const limited = await token('service-lasso:read service-lasso:logs:read', 'rate-actor', 'rate-client');
    assert.equal((await call(runtime, '', { headers: limited })).status, 200);
    const backoff = await call(runtime, '', { headers: limited });
    assert.equal(backoff.status, 429); assert.equal(backoff.error.code, 'limit_exceeded'); assert.equal(backoff.error.retryability, 'read_retry');
    assert.match(backoff.headers.get('retry-after'), /^[1-9][0-9]*$/);
    assert.equal(getLifecycleState(f.manifest.id).running, false);
  } finally {
    await runtime?.stop(); const closed = once(jwks, 'close'); jwks.close(); jwks.closeAllConnections?.(); await closed;
    f.restore(); resetLifecycleState(); await rm(f.tempRoot, { recursive: true, force: true });
  }
});


test('TR-1 Linux OS-private session discovers the same checkout terminal without transferring the admin token', { skip: process.platform !== 'linux' }, async () => {
  const f = await fixture(); let runtime;
  try {
    runtime = await startApiServer({ port: 0, servicesRoot: f.servicesRoot, workspaceRoot: f.workspaceRoot, autostart: false });
    const binding = { workspaceRoot: f.workspaceRoot, servicesRoot: f.servicesRoot, generationId: runtime.generationId, origin: new URL(runtime.url).origin };
    await assert.rejects(requestLocalTuiSession(binding));
    await ensureTestSecretsBrokerReady(f.workspaceRoot);
    await writeLocalOperatorAuthState(f.workspaceRoot, { token: 'fixture-admin-token-not-transferred', password: 'fixture-password', credentialsAcknowledged: false });
    await assert.rejects(requestLocalTuiSession(binding));
    await acknowledgeLocalOperatorFirstRun(f.workspaceRoot);
    const token = await requestLocalTuiSession(binding);
    assert.notEqual(token, 'fixture-admin-token-not-transferred');
    const headers = { authorization: `Bearer ${token}` };
    const metadata = await call(runtime, '', { headers });
    assert.equal(metadata.status, 200); assert.equal(metadata.data.serviceId, f.manifest.id);
    const forwarded = await call(runtime, '', { headers: { ...headers, forwarded: 'for=192.0.2.1' } });
    assert.equal(forwarded.status, 403); assert.equal(forwarded.error.code, 'permission_denied');
    await assert.rejects(requestLocalTuiSession({ ...binding, generationId: 'wrong-generation' }));
  } finally { await runtime?.stop(); f.restore(); await rm(f.tempRoot, { recursive: true, force: true }); }
});
