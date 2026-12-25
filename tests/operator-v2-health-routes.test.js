import test from 'node:test';
import assert from 'node:assert/strict';
import { createServer } from 'node:http';
import { once } from 'node:events';
import { readFile, rm } from 'node:fs/promises';
import { startApiServer } from '../dist/server/index.js';
import { getLifecycleState, setLifecycleState, resetLifecycleState } from '../dist/runtime/lifecycle/store.js';
import { discoverServices } from '../dist/runtime/discovery/discoverServices.js';
import { recordServiceHealthTransitionResult } from '../dist/runtime/health/history.js';
import { getServiceStatePaths } from '../dist/runtime/state/paths.js';
import { makeTempServicesRoot, writeExecutableFixtureService } from './test-helpers.js';

test('inventory observes current health, rejects stale success, matches detail and leaves history unchanged', async () => {
  resetLifecycleState();
  const { tempRoot, servicesRoot } = await makeTempServicesRoot('operator-health-2364-');
  let status = 200, probes = 0;
  const target = createServer((_req, res) => { probes++; res.writeHead(status); res.end('PRIVATE_BODY'); });
  target.listen(0, '127.0.0.1'); await once(target, 'listening');
  await writeExecutableFixtureService(servicesRoot, 'http', { healthcheck: { type: 'http', url: `http://127.0.0.1:${target.address().port}/PRIVATE_URL`, timeout: 500 } });
  await writeExecutableFixtureService(servicesRoot, 'process');
  await writeExecutableFixtureService(servicesRoot, 'missing', { healthcheck: null });
  const server = await startApiServer({ port: 0, servicesRoot });
  const services = await discoverServices(servicesRoot);
  for (const service of services) {
    const state = getLifecycleState(service.manifest.id);
    setLifecycleState(service.manifest.id, { ...state, running: true });
  }
  const http = services.find(s => s.manifest.id === 'http');
  await recordServiceHealthTransitionResult(http, { type: 'http', healthy: true, detail: 'stale success' });
  const historyPath = getServiceStatePaths(http.serviceRoot).health;
  const historyBefore = await readFile(historyPath, 'utf8');
  const inventory = async () => {
    const response = await fetch(`${server.url}/api/operator/v2/services`);
    assert.equal(response.status, 200);
    return (await response.json()).data.rows;
  };
  const health = rows => Object.fromEntries(rows.map(row => [row.serviceId, row.healthStatus]));
  try {
    assert.deepEqual(health(await inventory()), { http: 'healthy', missing: 'not_configured', process: 'healthy' });
    const beforeCached = probes;
    await inventory();
    assert.equal(probes, beforeCached, "rapid refresh coalesces probes");
    await new Promise(resolve => setTimeout(resolve, 1050));
    status = 503;
    assert.equal(health(await inventory()).http, 'unhealthy', 'historical success must not mask failure');
    const detail = await (await fetch(`${server.url}/api/operator/v2/services/http`)).json();
    assert.equal(detail.data.summary.healthStatus, 'unhealthy');
    await new Promise(resolve => setTimeout(resolve, 1050));
    status = 200;
    assert.equal(health(await inventory()).http, 'healthy');
    const state = getLifecycleState('http');
    setLifecycleState('http', { ...state, running: false });
    const beforeStopped = probes;
    assert.equal(health(await inventory()).http, 'unknown');
    assert.equal(probes, beforeStopped, 'unavailable lifecycle must not probe an unrelated listener');
    assert.equal(await readFile(historyPath, 'utf8'), historyBefore, 'GET must not persist transitions');
    assert.doesNotMatch(JSON.stringify(await inventory()), /PRIVATE_|stale success/);
  } finally {
    await server.stop(); target.closeAllConnections(); await new Promise(resolve => target.close(resolve));
    await rm(tempRoot, { recursive: true, force: true }); resetLifecycleState();
  }
});

test('observer caps concurrent probes and coalesces simultaneous reads', async () => {
  const { OperatorV2HealthObserver } = await import('../dist/server/operator-v2-health.js');
  const { tempRoot, servicesRoot } = await makeTempServicesRoot('operator-health-bounds-');
  let active = 0, peak = 0, probes = 0;
  const target = createServer((_req, res) => {
    active++; probes++; peak = Math.max(peak, active);
    setTimeout(() => { active--; res.end('ok'); }, 30);
  });
  target.listen(0, '127.0.0.1'); await once(target, 'listening');
  await writeExecutableFixtureService(servicesRoot, 'sample', { healthcheck: { type: 'http', url: `http://127.0.0.1:${target.address().port}` } });
  const [source] = await discoverServices(servicesRoot);
  const state = { ...getLifecycleState('sample'), running: true };
  const observer = new OperatorV2HealthObserver();
  const services = Array.from({ length: 12 }, (_, i) => ({ ...source, manifest: { ...source.manifest, id: `probe-${i}` } }));
  try {
    const results = await Promise.all(services.flatMap(service => [observer.observe(service, state, {}), observer.observe(service, state, {})]));
    assert.ok(results.every(result => result === 'healthy'));
    assert.equal(probes, 12);
    assert.equal(peak, 4);
  } finally {
    target.closeAllConnections(); await new Promise(resolve => target.close(resolve));
    await rm(tempRoot, { recursive: true, force: true });
  }
});

test('aggregate observations share a two-second timeout budget', async () => {
  const { OperatorV2HealthObserver } = await import('../dist/server/operator-v2-health.js');
  const { tempRoot, servicesRoot } = await makeTempServicesRoot('operator-health-deadline-');
  const target = createServer(() => {});
  target.listen(0, '127.0.0.1'); await once(target, 'listening');
  await writeExecutableFixtureService(servicesRoot, 'slow', { healthchecks: Array.from({ length: 16 }, (_, i) => ({ id: `slow-${i}`, type: 'http', url: `http://127.0.0.1:${target.address().port}`, timeout: 60_000 })) });
  const [source] = await discoverServices(servicesRoot);
  try {
    const started = performance.now();
    assert.equal(await new OperatorV2HealthObserver().observe(source, { ...getLifecycleState('slow'), running: true }, {}), 'unhealthy');
    assert.ok(performance.now() - started < 4_000, 'sixteen slow checks must not consume 32 seconds');
  } finally {
    target.closeAllConnections(); await new Promise(resolve => target.close(resolve));
    await rm(tempRoot, { recursive: true, force: true });
  }
});
