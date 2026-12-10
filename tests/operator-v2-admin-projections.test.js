import test from 'node:test';
import assert from 'node:assert/strict';
import { projectAdminSecurity, projectAdminMcp, projectAdminNetwork, projectAdminInstalled, projectAdminRoutes } from '../dist/server/operator-v2-admin-projections.js';
import { resolveRuntimeRequestAuth } from '../dist/runtime/auth/request-policy.js';
import { getLifecycleState } from '../dist/runtime/lifecycle/store.js';
import { buildServiceNetwork } from '../dist/runtime/operator/network.js';
import { buildEffectiveRouteMetadata } from '../dist/runtime/operator/endpoints.js';
import { getServiceLassoMcpCapabilities } from '../dist/runtime/operator/mcp.js';
import { ServiceRegistry } from '../dist/runtime/manager/ServiceRegistry.js';
import { DependencyGraph } from '../dist/runtime/manager/DependencyGraph.js';

const privateMarker = 'PRIVATE_PROJECTION_SENTINEL';
const service = {
  serviceRoot: '/private/service', manifestPath: '/private/service/service.json',
  manifest: { id: 'projection-app', name: 'Projection App', version: '1.2.3', role: 'service',
    env: { TOKEN: privateMarker }, ports: { http: 18445 },
    endpoints: [
      { id: 'http', kind: 'network', label: 'Web API', protocol: 'http', bind: '127.0.0.1', port: { default: 18445, strategy: 'fixed' }, exposure: 'public' },
      { id: 'remote', kind: 'url', label: 'Remote', url: `https://user:${privateMarker}@example.invalid/private/${privateMarker}?token=${privateMarker}#${privateMarker}` },
      { id: 'volume', kind: 'mount', label: 'Data volume', target: `/private/${privateMarker}` },
    ] },
};

test('AP-2 security projects actual effective grants and excludes identities and provider locations', () => {
  const auth = resolveRuntimeRequestAuth({ socket: { remoteAddress: '127.0.0.1' }, headers: {} }, {
    bindHost: '127.0.0.1', env: { SERVICE_LASSO_ZITADEL_ENABLED: 'true' }, localTokenConfigured: true,
    identityProviders: [{ id: privateMarker, label: privateMarker, kind: 'zitadel', startUrl: `https://${privateMarker}.invalid` }],
  });
  const rows = projectAdminSecurity(auth);
  const policy = rows.find(row => row.kind === 'policy');
  assert.equal(policy.localTokenConfigured, true);
  assert.equal(policy.remoteAuthRequired, false);
  const actor = rows.find(row => row.kind === 'current_actor');
  assert.equal(actor.actorKind, 'local-root');
  assert.ok(actor.permissions.includes('security:manage'));
  assert.equal(actor.permissions.includes('*'), false);
  assert.ok(rows.some(row => row.kind === 'group' && row.groupId === 'viewer'));
  assert.ok(rows.some(row => row.kind === 'permission' && row.permissionId === 'service:start'));
  assert.ok(rows.some(row => row.kind === 'provider' && row.providerKind === 'zitadel'));
  assert.doesNotMatch(JSON.stringify(rows), /PRIVATE_PROJECTION_SENTINEL|127\.0\.0\.1|startUrl|actorId|clientAddress/);
  const viewer = projectAdminSecurity({ ...auth, actor: { authenticated: true, kind: 'zitadel', actorId: privateMarker, roles: [privateMarker], permissions: ['workspace:read', privateMarker] } });
  assert.deepEqual(viewer.find(row => row.kind === 'current_actor').permissions, ['workspace:read']);
  assert.doesNotMatch(JSON.stringify(viewer), /PRIVATE_PROJECTION_SENTINEL/);
});

test('AP-3 MCP projects the existing capability inventory and real disabled status', () => {
  const registry = new ServiceRegistry([service]);
  const context = { version: 'test', servicesRoot: '/private', workspaceRoot: '/private/workspace', discovered: [service], registry, graph: new DependencyGraph(registry), sharedGlobalEnv: { TOKEN: privateMarker } };
  const capabilities = getServiceLassoMcpCapabilities(context, { operatingMode: 'read-only' });
  const rows = projectAdminMcp('read-only', capabilities);
  assert.ok(rows.some(row => row.kind === 'tool' && row.name === 'service_lasso_list_services'));
  assert.ok(rows.some(row => row.kind === 'resource' && row.name === 'Service inventory'));
  assert.equal(rows[0].guardedToolsAvailable, false);
  assert.doesNotMatch(JSON.stringify(rows), /PRIVATE_PROJECTION_SENTINEL|uri|schema|\/private|description/);
  assert.deepEqual(projectAdminMcp('disabled', null), [{ kind: 'status', rowId: 'mcp-status', mode: 'disabled', enabled: false, guardedToolsAvailable: false, durableOperationsAvailable: false }]);
  assert.throws(() => projectAdminMcp('guarded', capabilities), error => error.code === 'source_unavailable');
});

test('AP-4 network projects actual allocation while retaining declared and non-network endpoints safely', () => {
  const lifecycle = structuredClone(getLifecycleState(service.manifest.id));
  lifecycle.running = true;
  lifecycle.runtime.ports = { http: 18445 };
  const rows = projectAdminNetwork(buildServiceNetwork(service), lifecycle, 0);
  assert.equal(rows.find(row => row.endpointId === 'http').allocated, true);
  assert.equal(rows.find(row => row.endpointId === 'http').port, 18445);
  assert.equal(rows.find(row => row.endpointId === 'remote').allocated, false);
  assert.equal(rows.find(row => row.endpointId === 'volume').protocol, null);
  assert.doesNotMatch(JSON.stringify(rows), /PRIVATE_PROJECTION_SENTINEL|example\.invalid|127\.0\.0\.1|\/private|"url"\s*:|"bind"\s*:/);
  lifecycle.running = false;
  assert.equal(projectAdminNetwork(buildServiceNetwork(service), lifecycle, 0)[0].allocated, false);
  assert.throws(() => projectAdminNetwork({ ...buildServiceNetwork(service), serviceId: '../foreign' }, lifecycle, 0), error => error.code === 'source_unavailable');
});

test('AP-5 installed distinguishes actual installation from a discovered declaration and provider readiness', () => {
  const lifecycle = structuredClone(getLifecycleState(service.manifest.id));
  const declaration = projectAdminInstalled(service, lifecycle);
  assert.equal(declaration.installed, false);
  assert.equal(declaration.declaredVersion, '1.2.3');
  assert.equal(declaration.installedVersion, null);
  lifecycle.installed = true;
  lifecycle.configured = true;
  lifecycle.installArtifacts.artifact = { sourceType: 'github-release', tag: '2026.12.7-abcdef0', assetUrl: `https://${privateMarker}.invalid`, extractedPath: `/private/${privateMarker}` };
  const provider = projectAdminInstalled({ ...service, manifest: { ...service.manifest, role: 'provider' } }, lifecycle);
  assert.equal(provider.role, 'provider');
  assert.equal(provider.installed, true);
  assert.equal(provider.installedVersion, '2026.12.7-abcdef0');
  assert.equal(provider.running, false);
  assert.doesNotMatch(JSON.stringify(provider), /PRIVATE_PROJECTION_SENTINEL|\/private|manifestPath|env/);
  lifecycle.installArtifacts.artifact.sourceType = null;
  assert.equal(projectAdminInstalled(service, lifecycle).installedVersion, null);
});

test('AP-4/AP-6 supported legacy declarations keep usable neighbours visible', () => {
  const legacy = {
    ...service,
    manifest: { ...service.manifest, ports: { http: 18445, automatic: 0 }, endpoints: [
      ...service.manifest.endpoints,
      { id: 'api:external', kind: 'url', url: 'mailto:operator@example.invalid' },
      { id: 'automatic', kind: 'network', protocol: 'http', port: { strategy: 'automatic' } },
      { id: `legacy/${privateMarker}`, kind: 'url', url: 'ftp://example.invalid/data' },
      { id: 'x'.repeat(500), kind: 'url', url: 'https://example.invalid/' },
      { id: 'password=first-private', kind: 'url', url: 'https://example.invalid/' },
      { id: 'password=second-private', kind: 'url', url: 'https://example.invalid/' },
    ] },
  };
  const lifecycle = structuredClone(getLifecycleState(service.manifest.id));
  const rows = projectAdminNetwork(buildServiceNetwork(legacy), lifecycle, 0);
  assert.equal(rows.find(row => row.endpointId === 'http').port, 18445);
  assert.equal(rows.find(row => row.endpointId === 'api:external').protocol, null);
  assert.equal(rows.find(row => row.endpointId === 'automatic').port, null);
  const opaque = rows.filter(row => row.endpointId.startsWith('~'));
  assert.equal(opaque.length, 4);
  assert.notEqual(opaque[0].endpointId, opaque[1].endpointId);
  assert.equal(new Set(rows.map(row => row.rowId)).size, rows.length);
  assert.ok(opaque.every(row => /^~\d+$/.test(row.endpointId) && row.serviceId === 'projection-app'));
  assert.doesNotMatch(JSON.stringify(rows), /PRIVATE_PROJECTION_SENTINEL/);
  const routes = projectAdminRoutes(buildEffectiveRouteMetadata(legacy), false, 0);
  assert.equal(routes.find(row => row.endpointId === 'http').provider, 'traefik');
  assert.equal(routes.find(row => row.endpointId === 'api:external').protocol, null);
  assert.equal(routes.find(row => row.endpointId === 'automatic').port, null);
  assert.ok(routes.filter(row => row.endpointId.startsWith('~')).length >= 2);
  assert.equal(new Set(routes.map(row => row.rowId)).size, routes.length);
  assert.doesNotMatch(JSON.stringify(routes), /PRIVATE_PROJECTION_SENTINEL/);
});

test('AP-6 routes describe generated proxy intent without exposing host, path or credentials', () => {
  const source = buildEffectiveRouteMetadata(service);
  const rows = projectAdminRoutes(source, false, 0);
  const proxy = rows.find(row => row.endpointId === 'http');
  assert.equal(proxy.provider, 'traefik');
  assert.equal(proxy.intentOnly, true);
  assert.equal(proxy.runtimeRunning, false);
  assert.equal(proxy.traefik.tls, 'enabled');
  assert.ok(proxy.traefik.routerName);
  assert.equal(proxy.traefik.routerName, source.routes.find(route => route.endpoint.id === 'http').traefik.routerName);
  assert.equal(proxy.traefik.serviceName, source.routes.find(route => route.endpoint.id === 'http').traefik.serviceName);
  assert.equal(rows.find(row => row.endpointId === 'volume').provider, 'unsupported');
  assert.doesNotMatch(JSON.stringify(rows), /PRIVATE_PROJECTION_SENTINEL|example\.invalid|127\.0\.0\.1|\/private|"host"\s*:|"path"\s*:|"rule"\s*:|"bind"\s*:/);
});

test('AP-6 generated proxy names cannot reintroduce a redacted source identity', () => {
  const hidden = { ...service, manifest: { ...service.manifest,
    endpoints: [{ id: 'private_key_CONFIDENTIAL', label: 'Private endpoint', kind: 'network', protocol: 'http', port: { default: 18445 }, exposure: 'public' }] } };
  const rows = projectAdminRoutes(buildEffectiveRouteMetadata(hidden), false, 0);
  assert.equal(rows[0].endpointId, '~0');
  assert.equal(rows[0].intentOnly, true);
  assert.equal(rows[0].traefik.routerName, '~0');
  assert.doesNotMatch(JSON.stringify(rows), /CONFIDENTIAL|confidential|private_key|private-key/);
});

test('AP-4 endpoint identity and labels follow the existing route metadata privacy predicate', () => {
  const hidden = { ...service, manifest: { ...service.manifest,
    endpoints: [
      service.manifest.endpoints[0],
      { id: 'private_key_CONFIDENTIAL', label: 'private_key_CONFIDENTIAL_LABEL', kind: 'network', protocol: 'http', port: { default: 18446 } },
      { id: 'public-api', label: 'Public API', kind: 'network', protocol: 'http', port: { default: 18447 } },
    ] } };
  const rows = projectAdminNetwork(buildServiceNetwork(hidden), getLifecycleState(hidden.manifest.id), 0);
  assert.equal(rows[0].endpointId, 'http');
  assert.equal(rows[1].endpointId, '~1');
  assert.equal(rows[1].label, 'Endpoint');
  assert.equal(rows[2].endpointId, 'public-api');
  assert.equal(rows[2].label, 'Public API');
  assert.doesNotMatch(JSON.stringify(rows), /CONFIDENTIAL|private_key|private-key/);
});

test('AP-4/AP-6 snapshot row identity fits declared ID limits with maximum real source IDs', () => {
  const serviceId = 's'.repeat(128);
  const endpointId = 'e'.repeat(128);
  const maximum = { ...service, manifest: { ...service.manifest, id: serviceId,
    endpoints: [{ id: endpointId, kind: 'network', protocol: 'http', port: { default: 18445 }, exposure: 'public' }] } };
  const network = projectAdminNetwork(buildServiceNetwork(maximum), getLifecycleState(serviceId), 123);
  const routes = projectAdminRoutes(buildEffectiveRouteMetadata(maximum), false, 123);
  for (const row of [network.find(row => row.endpointId === endpointId), routes.find(row => row.endpointId === endpointId)]) {
    assert.ok(row);
    assert.equal(row.serviceId, serviceId);
    assert.equal(row.endpointId, endpointId);
  }
  for (const row of [...network, ...routes]) {
    assert.ok(Buffer.byteLength(row.rowId) <= 128);
    assert.match(row.rowId, /^[A-Za-z0-9][A-Za-z0-9._-]*$/);
  }
  assert.notEqual(network[0].rowId, projectAdminNetwork(buildServiceNetwork(maximum), getLifecycleState(serviceId), 124)[0].rowId);
  assert.notEqual(routes[0].rowId, projectAdminRoutes(buildEffectiveRouteMetadata(maximum), false, 124)[0].rowId);
});
