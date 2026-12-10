import test from 'node:test';
import assert from 'node:assert/strict';
import { createServer, request as httpRequest } from 'node:http';
import { once } from 'node:events';
import { rename, rm } from 'node:fs/promises';
import { exportJWK, generateKeyPair, SignJWT } from 'jose';
import { startApiServer } from '../dist/server/index.js';
import { makeTempServicesRoot, writeManifest } from './test-helpers.js';

const remote = {
  'x-service-lasso-internal-proxy': 'serviceadmin', 'x-service-lasso-proxy': 'serviceadmin',
  'x-service-lasso-trusted-ingress': 'serviceadmin-loopback', 'x-service-lasso-client-address': '192.0.2.19',
  'x-service-lasso-zitadel-user-id': 'PRIVATE_TELEMETRY_ACTOR', 'x-service-lasso-zitadel-roles': 'viewer',
};
async function fixture(identity = {}) {
  const roots = await makeTempServicesRoot('operator-v2-telemetry-');
  await writeManifest(roots.servicesRoot, '@telemetry-provider', {
    id: '@telemetry-provider', name: 'Telemetry provider', description: 'Owned telemetry read fixture', role: 'provider', version: '1.2.3',
    provides: { telemetry: '1.2.3' }, env: { PRIVATE_TOKEN: 'PRIVATE_TELEMETRY_VALUE' },
  });
  let runtime;
  try { runtime = await startApiServer({ ...roots, port: 0, autostart: false, mcpHttpIdentity: { env: { SERVICE_LASSO_MCP_MODE: 'read-only', ...identity } } }); }
  catch (error) { await rm(roots.tempRoot, { recursive: true, force: true }); throw error; }
  const read = async (suffix = '/telemetry', headers = {}) => {
    const response = await fetch(runtime.url + '/api/operator/v2' + suffix, { headers });
    const raw = await response.text();
    assert.doesNotMatch(raw, /PRIVATE_TELEMETRY|192\.0\.2\.19|"attributes"|"routeTemplate"|"reason"|"endpoint"|"headers"/);
    return { status: response.status, data: JSON.parse(raw).data, error: JSON.parse(raw).error, headers: response.headers };
  };
  return { ...roots, runtime, read, close: async () => { await runtime.stop(); await rm(roots.tempRoot, { recursive: true, force: true }); } };
}

test('TEL-1/TEL-3 actual telemetry observes requests and preserves stack/sample reads', async () => {
  const context = await fixture();
  try {
    const first = await context.read();
    assert.equal(first.status, 200);
    assert.equal(first.headers.get('cache-control'), 'no-store');
    const summary = first.data.rows.find(row => row.kind === 'api_summary');
    assert.equal(summary.serviceCount, 1);
    assert.equal(summary.retainedCount, 0);
    assert.equal(summary.droppedCount, 0);
    assert.equal(summary.totalObservedCount, 0);
    assert.deepEqual(first.data.rows.map(row => row.kind), ['exporter', 'api_summary']);
    const exporter = first.data.rows.find(row => row.kind === 'exporter');
    assert.equal(exporter.status, 'disabled');
    assert.equal(exporter.lastAttemptAt, null);
    const previousCount = summary.totalObservedCount;
    await fetch(context.runtime.url + '/api/health');
    const next = await context.read();
    assert.ok(next.data.rows.find(row => row.kind === 'api_summary').totalObservedCount >= previousCount + 2);
    assert.ok(next.data.rows.some(row => row.kind === 'api_status' && row.bucket === '2xx' && row.count > 0));
    assert.ok(next.data.rows.some(row => row.kind === 'api_latency' && row.count > 0));
    assert.ok(next.data.rows.every(row => Number.isFinite(Date.parse(row.observedAt))));
    assert.equal(new Set(next.data.rows.map(row => row.observedAt)).size, 1);
    const stack = await context.read('/stack-runtime?serviceId=%40telemetry-provider');
    assert.equal(stack.status, 200);
    assert.equal(stack.data.rows[0].uptimeMs, null);
    assert.equal(stack.data.rows[0].restartCount, null);
    const samples = await context.read('/health-check-samples?serviceId=%40telemetry-provider');
    assert.equal(samples.status, 200);
    assert.deepEqual(samples.data.rows, [{ serviceId: '@telemetry-provider', state: 'not_configured', samples: [] }]);
    for (const suffix of ['?limit=0', '?limit=26', '?limit=1&limit=2', '?other=true', '?cursor=invalid']) {
      assert.equal((await context.read('/telemetry' + suffix)).status, 400);
    }
    const page = (await context.read('/telemetry?limit=1')).data;
    assert.ok(page.nextCursor);
    const continuation = await context.read('/telemetry?limit=1&cursor=' + page.nextCursor);
    assert.equal(continuation.status, 200);
    assert.equal(continuation.data.snapshotId, page.snapshotId);
    assert.equal(continuation.data.rows[0].observedAt, page.rows[0].observedAt);
    assert.notDeepEqual(continuation.data.rows, page.rows);
    assert.equal((await context.read('/telemetry', remote)).status, 403);
    assert.equal((await context.read('/telemetry', { ...remote, 'x-service-lasso-zitadel-user-id': '' })).status, 401);
    assert.equal((await context.read('/telemetry', { origin: 'https://untrusted.invalid' })).status, 403);
    const hostileHostStatus = await new Promise((resolve, reject) => {
      const request = httpRequest(context.runtime.url + '/api/operator/v2/telemetry', { headers: { host: 'untrusted.invalid' } }, response => {
        response.resume();
        response.once('end', () => resolve(response.statusCode));
      });
      request.once('error', reject);
      request.end();
    });
    assert.equal(hostileHostStatus, 403);
    const unsupported = await fetch(context.runtime.url + '/api/operator/v2/telemetry', { method: 'POST' });
    assert.equal(unsupported.status, 404);
    await unsupported.body.cancel();
    const held = context.servicesRoot + '.held';
    await rename(context.servicesRoot, held);
    try {
      const unavailable = await context.read();
      assert.equal(unavailable.status, 503);
      assert.equal(unavailable.error.code, 'source_unavailable');
    }
    finally { await rename(held, context.servicesRoot); }
  } finally { await context.close(); }
});

test('TEL-2 actual OAuth diagnostic scope and actor binding govern telemetry', async () => {
  const { privateKey, publicKey } = await generateKeyPair('RS256');
  const jwks = createServer((_request, response) => {
    response.setHeader('content-type', 'application/json');
    response.end(JSON.stringify({ keys: [{ ...publicKeyJwk, kid: 'telemetry-key', alg: 'RS256', use: 'sig' }] }));
  });
  const publicKeyJwk = await exportJWK(publicKey);
  jwks.listen(0, '127.0.0.1'); await once(jwks, 'listening');
  const identity = { SERVICE_LASSO_MCP_OAUTH_ISSUER: 'https://telemetry.example',
    SERVICE_LASSO_MCP_OAUTH_JWKS_URI: `http://127.0.0.1:${jwks.address().port}/jwks`,
    SERVICE_LASSO_MCP_RESOURCE_URI: 'https://telemetry.example/api/mcp', SERVICE_LASSO_MCP_OAUTH_AUDIENCE: 'telemetry-fixture' };
  let context;
  try {
    context = await fixture(identity);
    const token = async (scope, actor = 'telemetry-observer', client = 'telemetry-client') => ({ authorization: 'Bearer ' + await new SignJWT({ client_id: client, scope })
      .setProtectedHeader({ alg: 'RS256', kid: 'telemetry-key' }).setIssuer(identity.SERVICE_LASSO_MCP_OAUTH_ISSUER)
      .setAudience(identity.SERVICE_LASSO_MCP_OAUTH_AUDIENCE).setSubject(actor).setIssuedAt().setExpirationTime('5m').sign(privateKey) });
    assert.equal((await context.read()).status, 401);
    assert.equal((await context.read('/telemetry', await token('service-lasso:read'))).status, 403);
    const accepted = await token('service-lasso:read service-lasso:logs:read');
    assert.equal((await context.read('/telemetry', accepted)).status, 200);
    assert.equal((await context.read('/telemetry', { ...accepted, ...remote })).status, 403);
    const page = (await context.read('/telemetry?limit=1', accepted)).data;
    const suffix = '/telemetry?limit=1&cursor=' + page.nextCursor;
    assert.equal((await context.read(suffix, accepted)).status, 200);
    assert.equal((await context.read(suffix, await token('service-lasso:read service-lasso:logs:read', 'other-actor'))).status, 409);
    assert.equal((await context.read(suffix, await token('service-lasso:read service-lasso:logs:read', 'telemetry-observer', 'other-client'))).status, 409);
    assert.equal((await context.read(suffix, await token('service-lasso:logs:read service-lasso:read service-lasso:read'))).status, 200);
  } finally {
    await context?.close(); jwks.close(); await once(jwks, 'close');
  }
});

test('TEL-1/TEL-2 configured exporter metadata reads send no collector request', async () => {
  let collectorRequests = 0;
  const collector = createServer((_request, response) => { collectorRequests++; response.end(); });
  collector.listen(0, '127.0.0.1'); await once(collector, 'listening');
  const names = ['SERVICE_LASSO_OTEL_ENABLED', 'OTEL_EXPORTER_OTLP_ENDPOINT', 'OTEL_EXPORTER_OTLP_HEADERS',
    'SERVICE_LASSO_OTEL_EXPORT_MODE', 'SERVICE_LASSO_OTEL_CONTINUOUS_EXPORT'];
  const previous = Object.fromEntries(names.map(name => [name, process.env[name]]));
  let context;
  try {
    Object.assign(process.env, { SERVICE_LASSO_OTEL_ENABLED: '1',
      OTEL_EXPORTER_OTLP_ENDPOINT: `http://127.0.0.1:${collector.address().port}/PRIVATE_TELEMETRY_COLLECTOR`,
      OTEL_EXPORTER_OTLP_HEADERS: 'authorization=PRIVATE_TELEMETRY_HEADER',
      SERVICE_LASSO_OTEL_EXPORT_MODE: 'dry-run', SERVICE_LASSO_OTEL_CONTINUOUS_EXPORT: '0' });
    context = await fixture();
    for (let read = 0; read < 3; read++) {
      const result = await context.read();
      assert.equal(result.status, 200);
      const exporter = result.data.rows.find(row => row.kind === 'exporter');
      assert.equal(exporter.status, 'configured');
      assert.equal(exporter.endpointConfigured, true);
      assert.equal(exporter.headersConfigured, true);
      assert.equal(exporter.exportMode, 'dry_run');
      assert.equal(exporter.continuousStatus, 'disabled');
      assert.equal(exporter.lastAttemptAt, null);
    }
    assert.equal(collectorRequests, 0);
  } finally {
    await context?.close();
    for (const name of names) {
      if (previous[name] === undefined) delete process.env[name];
      else process.env[name] = previous[name];
    }
    collector.close(); await once(collector, 'close');
  }
});
