import test from 'node:test';
import assert from 'node:assert/strict';
import { rename, rm } from 'node:fs/promises';
import path from 'node:path';
import { createServer, request as httpRequest } from 'node:http';
import { once } from 'node:events';
import { exportJWK, generateKeyPair, SignJWT } from 'jose';
import { startApiServer } from '../dist/server/index.js';
import { makeTempServicesRoot, writeManifest } from './test-helpers.js';

const paths = ['security', 'mcp', 'network', 'installed', 'routes'];
const privateMarker = 'PRIVATE_ADMIN_ROUTE_SENTINEL';
const trustedRemote = {
  'x-service-lasso-internal-proxy': 'serviceadmin',
  'x-service-lasso-proxy': 'serviceadmin',
  'x-service-lasso-trusted-ingress': 'serviceadmin-loopback',
  'x-service-lasso-client-address': '192.0.2.44',
  'x-service-lasso-zitadel-user-id': privateMarker,
  'x-service-lasso-zitadel-roles': 'viewer',
};

async function fixture(mode = 'read-only', identityEnvironment = {}) {
  const { tempRoot, servicesRoot, workspaceRoot } = await makeTempServicesRoot('service-lasso-admin-v2-');
  await writeManifest(servicesRoot, 'admin-read-app', {
    id: 'admin-read-app', name: 'Read App', description: 'Admin projection fixture', version: '4.5.6', executable: process.execPath,
    env: { PRIVATE_TOKEN: privateMarker },
    endpoints: [{ id: 'web', kind: 'network', label: 'HTTP service', protocol: 'http', port: { default: 18387, strategy: 'fixed' }, exposure: 'public' }],
  });
  await writeManifest(servicesRoot, '@read-provider', {
    id: '@read-provider', name: 'Read Provider', description: 'Provider projection fixture', version: '2.3.4', role: 'provider', provides: { 'read-fixture': '2.3.4' },
  });
  const registryKeys = ['SERVICE_LASSO_INSTANCE_REGISTRY_PATH', 'SERVICE_LASSO_HOST_PORT_REGISTRY_PATH'];
  const originalRegistryEnvironment = Object.fromEntries(registryKeys.map(key => [key, process.env[key]]));
  process.env.SERVICE_LASSO_INSTANCE_REGISTRY_PATH = path.join(tempRoot, 'instances.json');
  process.env.SERVICE_LASSO_HOST_PORT_REGISTRY_PATH = path.join(tempRoot, 'endpoint-allocations.json');
  const restoreRegistryEnvironment = () => {
    for (const [key, value] of Object.entries(originalRegistryEnvironment)) {
      if (value === undefined) delete process.env[key];
      else process.env[key] = value;
    }
  };
  let runtime;
  const identityEnvironmentValues = { SERVICE_LASSO_MCP_MODE: mode, ...identityEnvironment };
  try {
    runtime = await startApiServer({ port: 0, servicesRoot, workspaceRoot, autostart: false, mcpHttpIdentity: { env: identityEnvironmentValues } });
  } catch (error) {
    restoreRegistryEnvironment();
    await rm(tempRoot, { recursive: true, force: true });
    throw error;
  }
  const read = async (suffix, headers = {}) => {
    const response = await fetch(`${runtime.url}/api/operator/v2/${suffix}`, { headers });
    const text = await response.text();
    assert.doesNotMatch(text, /PRIVATE_ADMIN_ROUTE_SENTINEL|192\.0\.2\.44|"bind"\s*:|"env"\s*:|"actorId"\s*:|"startUrl"\s*:/);
    return { status: response.status, body: JSON.parse(text), headers: response.headers };
  };
  const install = async confirmed => fetch(`${runtime.url}/api/services/%40read-provider/install`, {
    method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ confirm: confirmed }),
  });
  return { runtime, read, install, servicesRoot, identityEnvironment: identityEnvironmentValues,
    cleanup: async () => { await runtime.stop(); restoreRegistryEnvironment(); await rm(tempRoot, { recursive: true, force: true }); } };
}

test('AP-1..7 actual HTTP exposes real populated sources and keeps snapshot/permission boundaries', async () => {
  const { runtime, read, install, cleanup } = await fixture();
  try {
    const pages = {};
    for (const name of paths) {
      const result = await read(name);
      assert.equal(result.status, 200, name);
      assert.equal(result.body.contractVersion, 'service-lasso-operator.v2');
      pages[name] = result.body.data;
      assert.ok(pages[name].rows.length > 0, name);
      assert.ok(pages[name].snapshotId);
      assert.ok(pages[name].sourceRevision);
      for (const query of ['?limit=0', '?limit=26', '?limit=1&limit=2', '?unknown=1', '?cursor=invalid']) {
        assert.equal((await read(name + query)).status, 400, `${name}${query}`);
      }
    }
    assert.ok(pages.security.rows.some(row => row.kind === 'group'));
    assert.ok(pages.mcp.rows.some(row => row.kind === 'tool' && row.name === 'service_lasso_list_services'));
    assert.equal(pages.network.rows.find(row => row.serviceId === 'admin-read-app').allocated, false);
    const installed = pages.installed.rows.find(row => row.serviceId === 'admin-read-app');
    assert.equal(installed.installed, false);
    assert.equal(installed.declaredVersion, '4.5.6');
    const route = pages.routes.rows.find(row => row.serviceId === 'admin-read-app');
    assert.equal(route.provider, 'traefik');
    assert.equal(route.intentOnly, true);
    assert.equal(route.runtimeRunning, false);

    const unconfirmed = await install(false);
    assert.equal(unconfirmed.status, 409);
    assert.equal((await unconfirmed.json()).error, 'confirmation_required');
    assert.equal((await read('installed')).body.data.rows.find(row => row.serviceId === '@read-provider').installed, false);
    assert.equal((await install(true)).status, 200);
    const providerReadback = (await read('installed')).body.data.rows.find(row => row.serviceId === '@read-provider');
    assert.equal(providerReadback.installed, true);
    assert.equal(providerReadback.running, false);
    assert.equal(providerReadback.declaredVersion, '2.3.4');
    assert.equal(providerReadback.installedVersion, null);

    const first = (await read('security?limit=1')).body.data;
    assert.ok(first.nextCursor);
    const continuation = await read('security?limit=1&cursor=' + first.nextCursor);
    assert.equal(continuation.status, 200);
    assert.equal(continuation.body.data.snapshotId, first.snapshotId);
    assert.notDeepEqual(continuation.body.data.rows, first.rows);
    assert.equal((await read('security?limit=1&cursor=' + first.nextCursor, trustedRemote)).status, 409);
    assert.equal((await read('network?limit=1&cursor=' + first.nextCursor)).status, 409);
    const denied = { ...trustedRemote, 'x-service-lasso-zitadel-roles': 'service-identity' };
    for (const name of paths) {
      assert.equal((await read(name, denied)).status, 403, name);
      assert.equal((await read(name, { ...trustedRemote, 'x-service-lasso-zitadel-user-id': '' })).status, 401, name);
    }
    assert.equal((await read('mcp', { origin: 'https://untrusted.invalid' })).status, 403);
    const hostileHostStatus = await new Promise((resolve, reject) => {
      const request = httpRequest(`${runtime.url}/api/operator/v2/mcp`, { headers: { host: 'untrusted.invalid' } }, response => {
        response.resume();
        response.once('end', () => resolve(response.statusCode));
      });
      request.once('error', reject);
      request.end();
    });
    assert.equal(hostileHostStatus, 403);
  } finally { await cleanup(); }
});

test('AP-3 actual disabled MCP remains observable with zero advertised capability rows', async () => {
  const { read, cleanup } = await fixture('disabled');
  try {
    const result = await read('mcp');
    assert.equal(result.status, 200);
    assert.deepEqual(result.body.data.rows, [{ kind: 'status', rowId: 'mcp-status', mode: 'disabled', enabled: false, guardedToolsAvailable: false, durableOperationsAvailable: false }]);
  } finally { await cleanup(); }
});

test('AP-1 actual missing source reports unavailable and genuine empty discovery remains empty', async () => {
  const context = await fixture();
  const heldRoot = context.servicesRoot + '.held';
  try {
    await rename(context.servicesRoot, heldRoot);
    try {
      for (const name of ['network', 'installed', 'routes', 'mcp']) {
        const result = await context.read(name);
        assert.equal(result.status, 503, name);
        assert.equal(result.body.error.code, 'source_unavailable');
      }
      assert.equal((await context.read('security')).status, 200);
    } finally { await rename(heldRoot, context.servicesRoot); }
    await rm(path.join(context.servicesRoot, 'admin-read-app'), { recursive: true });
    await rm(path.join(context.servicesRoot, '@read-provider'), { recursive: true });
    for (const name of ['network', 'installed', 'routes']) {
      const result = await context.read(name);
      assert.equal(result.status, 200);
      assert.deepEqual(result.body.data.rows, []);
    }
  } finally { await context.cleanup(); }
});

test('AP-1/AP-3 actual OAuth read scope and workspace profile govern MCP inventory admission', async () => {
  const { privateKey, publicKey } = await generateKeyPair('RS256');
  const key = { ...await exportJWK(publicKey), kid: 'admin-read-key', alg: 'RS256', use: 'sig' };
  const jwks = createServer((_request, response) => {
    response.setHeader('content-type', 'application/json');
    response.end(JSON.stringify({ keys: [key] }));
  });
  jwks.listen(0, '127.0.0.1');
  await once(jwks, 'listening');
  const env = { SERVICE_LASSO_MCP_OAUTH_ISSUER: 'https://admin-read.example',
    SERVICE_LASSO_MCP_OAUTH_JWKS_URI: `http://127.0.0.1:${jwks.address().port}/jwks`,
    SERVICE_LASSO_MCP_RESOURCE_URI: 'https://admin-read.example/api/mcp', SERVICE_LASSO_MCP_OAUTH_AUDIENCE: 'admin-read-fixture' };
  let context;
  try {
    context = await fixture('guarded', env);
    const token = async (scope, actor = 'admin-read-observer', client = 'admin-read-client') => ({ authorization: 'Bearer ' + await new SignJWT({ client_id: client, scope })
      .setProtectedHeader({ alg: 'RS256', kid: 'admin-read-key' }).setIssuer(env.SERVICE_LASSO_MCP_OAUTH_ISSUER)
      .setAudience(env.SERVICE_LASSO_MCP_OAUTH_AUDIENCE).setSubject(actor).setIssuedAt().setExpirationTime('5m').sign(privateKey) });
    assert.equal((await context.read('mcp')).status, 401);
    assert.equal((await context.read('mcp', await token('service-lasso:logs:read'))).status, 403);
    const observer = await token('service-lasso:read');
    assert.equal((await context.read('mcp', { ...observer, ...trustedRemote, 'x-service-lasso-zitadel-roles': 'service-identity' })).status, 403);
    const accepted = await context.read('mcp', observer);
    assert.equal(accepted.status, 200);
    assert.equal(accepted.body.data.rows[0].mode, 'guarded');
    assert.ok(accepted.body.data.rows.some(row => row.kind === 'tool' && row.name === 'service_lasso_list_services'));
    assert.deepEqual(accepted.body.data.rows.slice(0, 3).map(row => row.kind), ['status', 'tool', 'tool']);
    const first = (await context.read('mcp?limit=1', observer)).body.data;
    assert.ok(first.nextCursor);
    const continuation = 'mcp?limit=1&cursor=' + first.nextCursor;
    assert.equal((await context.read(continuation, observer)).status, 200);
    assert.equal((await context.read(continuation, await token('service-lasso:read', 'different-actor'))).status, 409);
    assert.equal((await context.read(continuation, await token('service-lasso:read', 'admin-read-observer', 'different-client'))).status, 409);
    const scopedFirst = (await context.read('mcp?limit=1', await token('service-lasso:read service-lasso:logs:read'))).body.data;
    const scopedContinuation = 'mcp?limit=1&cursor=' + scopedFirst.nextCursor;
    assert.equal((await context.read(scopedContinuation, await token('service-lasso:logs:read service-lasso:read service-lasso:read'))).status, 200);
    assert.equal((await context.read(scopedContinuation, observer)).status, 409);
    context.identityEnvironment.SERVICE_LASSO_MCP_MODE = 'read-only';
    assert.equal((await context.read(continuation, observer)).status, 409);
    const readOnly = await context.read('mcp', observer);
    assert.equal(readOnly.status, 200);
    assert.equal(readOnly.body.data.rows[0].mode, 'read-only');
    assert.equal(readOnly.body.data.rows[0].guardedToolsAvailable, false);
    assert.equal(readOnly.body.data.rows.some(row => row.name === 'service_lasso_start_service'), false);
    assert.equal((await context.read('mcp', { ...observer, origin: 'https://untrusted.invalid' })).status, 403);
    await context.cleanup();
    context = undefined;
    context = await fixture('guarded', { ...env, SERVICE_LASSO_MCP_RATE_LIMIT_PER_ACTOR: '1' });
    assert.equal((await context.read('mcp', observer)).status, 200);
    const limited = await context.read('mcp', observer);
    assert.equal(limited.status, 429);
    assert.equal(limited.body.error.code, 'limit_exceeded');
    assert.ok(Number(limited.headers.get('retry-after')) > 0);
  } finally {
    if (context) await context.cleanup();
    jwks.close();
    await once(jwks, 'close');
  }
});
