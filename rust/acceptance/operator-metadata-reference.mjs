// Pure projection comparison. This is not real HTTP/client admission evidence.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
const [binary, dist] = process.argv.slice(2);
assert(binary && dist, 'absolute fixture binary and reference dist required');
const { projectAdminSecurity, projectAdminMcp } = await import(pathToFileURL(resolve(dist, 'server/operator-v2-admin-projections.js')));
const { getServiceLassoMcpCapabilities } = await import(pathToFileURL(resolve(dist, 'runtime/operator/mcp.js')));
const native = mode => JSON.parse(execFileSync(resolve(binary), [mode], { env: { PATH: '', SystemRoot: process.env.SystemRoot }, encoding: 'utf8', maxBuffer: 1 << 20 }));
const auth = { actor: { authenticated: true, kind: 'local-token', actorId: 'private-marker-not-projected', permissions: ['*'] }, policy: { remoteAuthRequired: true, trustProxyHeaders: false, zitadelEnabled: false, localTokenConfigured: true, localOperatorConfigured: false, forceSso: false, firstRunPending: false, credentialsAcknowledged: true, identityProviders: [] } };
const expected = projectAdminSecurity(auth);
assert.deepEqual(native('security-admin').rows, expected);
const observer = native('security-observer').rows;
assert.deepEqual(observer.filter(r => r.kind !== 'current_actor'), expected.filter(r => r.kind !== 'current_actor'));
assert.deepEqual(observer.find(r => r.kind === 'current_actor').permissions, ['workspace:read']);
assert.deepEqual(native('mcp-disabled').rows, projectAdminMcp('disabled', null));
for (const [fixture, mode] of [['mcp-read', 'read-only'], ['mcp-guarded', 'guarded']]) {
  const actual = native(fixture);
  const capabilities = getServiceLassoMcpCapabilities({ discovered: [], version: 'fixture', workspaceRoot: '/reference-only', guardedActionFacade: {}, mcpOperatingMode: mode });
  for (const key of ['tools', 'resources', 'resourceTemplates']) {
    capabilities[key] = actual.authority[key].map(name => {
      const descriptor = capabilities[key].find(row => row.name === name);
      assert(descriptor, `${fixture}: native name absent from reference ${key}`);
      return descriptor;
    });
  }
  assert.deepEqual(actual.rows, projectAdminMcp(mode, capabilities));
}
assert.equal(native('unavailable'), null);
console.log(JSON.stringify({ classification: 'pure-projector-reference-comparison', status: 'PASS', cases: 6, nativeObserverPermissions: 'preserved-read-only-not-reference-local-token-owner-shortcut', httpAdmission: false }));
