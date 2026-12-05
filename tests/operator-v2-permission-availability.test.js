import test from 'node:test';
import assert from 'node:assert/strict';
import { once } from 'node:events';
import { createServer } from 'node:http';
import { rm } from 'node:fs/promises';
import { exportJWK, generateKeyPair, SignJWT } from 'jose';
import { startApiServer } from '../dist/server/index.js';
import { readAuditEvents } from '../dist/runtime/audit/store.js';
import { makeTempServicesRoot, writeExecutableFixtureService } from './test-helpers.js';

test('#1974 real guarded OAuth distinguishes profile denial from missing dependencies', async () => {
  const root = await makeTempServicesRoot('operator-v2-profile-');
  const { privateKey, publicKey } = await generateKeyPair('RS256');
  const jwk = { ...await exportJWK(publicKey), kid: 'availability-fixture', alg: 'RS256', use: 'sig' };
  const jwks = createServer((_request, response) => {
    response.setHeader('content-type', 'application/json');
    response.end(JSON.stringify({ keys: [jwk] }));
  });
  jwks.listen(0, '127.0.0.1');
  await once(jwks, 'listening');
  let runtime;
  try {
    await writeExecutableFixtureService(root.servicesRoot, 'dependent', { depend_on: ['missing-provider'], autostart: false });
    const env = {
      SERVICE_LASSO_MCP_MODE: 'guarded',
      SERVICE_LASSO_MCP_OAUTH_ISSUER: 'https://availability.example',
      SERVICE_LASSO_MCP_OAUTH_JWKS_URI: `http://127.0.0.1:${jwks.address().port}/jwks`,
      SERVICE_LASSO_MCP_RESOURCE_URI: 'https://availability.example/api/mcp',
      SERVICE_LASSO_MCP_OAUTH_AUDIENCE: 'availability-fixture',
    };
    runtime = await startApiServer({ port: 0, ...root, autostart: false, mcpHttpIdentity: { env } });
    const token = scope => new SignJWT({ client_id: 'availability-client', scope })
      .setProtectedHeader({ alg: 'RS256', kid: 'availability-fixture' })
      .setIssuer(env.SERVICE_LASSO_MCP_OAUTH_ISSUER).setAudience(env.SERVICE_LASSO_MCP_OAUTH_AUDIENCE)
      .setSubject('availability-actor').setIssuedAt().setExpirationTime('5m').sign(privateKey);
    const observer = await token('service-lasso:read');
    const operator = await token('service-lasso:read service-lasso:lifecycle:write');
    const read = async credential => {
      const response = await fetch(`${runtime.url}/api/operator/v2/services/dependent/lifecycle-availability`, {
        headers: { authorization: `Bearer ${credential}` },
      });
      assert.equal(response.status, 200);
      const payload = await response.json();
      assert.equal(payload.contractVersion, 'service-lasso-operator.v2');
      return payload.data;
    };
    const denied = await read(observer);
    const startDenied = denied.capabilities.find(row => row.id === 'service_start');
    assert.deepEqual(startDenied.availability, { supported: true, available: false, reasonCode: 'permission_denied' });
    assert.equal(denied.mutationBindings.find(row => row.actionId === 'service_start').expectedRevision, null);
    const audit = await readAuditEvents({ workspaceRoot: root.workspaceRoot });
    assert.ok(audit.events.some(row => row.action === 'mcp.action.denied' && row.reason === 'insufficient_profile'));
    assert.ok(!audit.events.some(row => row.action === 'mcp.operation.started'));
    const blocked = await read(operator);
    assert.deepEqual(blocked.capabilities.find(row => row.id === 'service_start').availability,
      { supported: true, available: false, reasonCode: 'dependency_blocked' });
    assert.equal(blocked.mutationBindings.find(row => row.actionId === 'service_start').expectedRevision, null);
  } finally {
    await runtime?.stop();
    const closed = once(jwks, 'close');
    jwks.close();
    jwks.closeAllConnections?.();
    await closed;
    await rm(root.tempRoot, { recursive: true, force: true });
  }
});
