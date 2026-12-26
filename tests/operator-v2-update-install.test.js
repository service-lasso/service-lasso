import test from 'node:test';
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { createServer } from 'node:http';
import { once } from 'node:events';
import { mkdir, readFile, writeFile, rm } from 'node:fs/promises';
import path from 'node:path';
import { exportJWK, generateKeyPair, SignJWT } from 'jose';
import { ZipArchive } from './helpers/zip-fixture.mjs';
import { startApiServer } from '../dist/server/index.js';
import { resetLifecycleState } from '../dist/runtime/lifecycle/store.js';
import { makeTempServicesRoot, writeManifest } from './test-helpers.js';

const route = '/api/operator/v2/services/update-fixture';
const maintainerScopes = 'service-lasso:read service-lasso:lifecycle:write service-lasso:config:write service-lasso:update:write';
async function fixture() {
  resetLifecycleState();
  const root = await makeTempServicesRoot('operator-update-2372-');
  const { privateKey, publicKey } = await generateKeyPair('RS256');
  const jwk = { ...await exportJWK(publicKey), kid: 'update-2372', alg: 'RS256', use: 'sig' };
  const zip = new ZipArchive();
  zip.addFile('runtime/update-fixture.mjs', Buffer.from('console.log("verified-new-artifact");\n'));
  const archive = zip.toBuffer(), digest = createHash('sha256').update(archive).digest('hex');
  let downloads = 0;
  const releases = createServer((request, response) => {
    const base = `http://127.0.0.1:${releases.address().port}`;
    if (request.url === '/jwks') {
      response.setHeader('content-type', 'application/json'); response.end(JSON.stringify({ keys: [jwk] }));
    } else if (request.url === '/repos/service-lasso/update-fixture/releases/latest') {
      response.setHeader('content-type', 'application/json');
      response.end(JSON.stringify({ tag_name: 'new', name: 'new', html_url: `${base}/new`, published_at: '2026-01-01T00:00:00Z',
        assets: [{ name: 'update.zip', browser_download_url: `${base}/update.zip`, digest: `sha256:${digest}` }] }));
    } else if (request.url === '/update.zip') { downloads++; response.end(archive); }
    else { response.writeHead(404); response.end(); }
  });
  releases.listen(0, '127.0.0.1'); await once(releases, 'listening');
  const env = { SERVICE_LASSO_MCP_MODE: 'guarded', SERVICE_LASSO_MCP_OAUTH_ISSUER: 'https://update-2372.example',
    SERVICE_LASSO_MCP_OAUTH_JWKS_URI: `http://127.0.0.1:${releases.address().port}/jwks`,
    SERVICE_LASSO_MCP_RESOURCE_URI: 'https://update-2372.example/api/mcp', SERVICE_LASSO_MCP_OAUTH_AUDIENCE: 'update-2372' };
  const serviceRoot = await writeManifest(root.servicesRoot, 'update-fixture', {
    id: 'update-fixture', name: 'Verified update fixture', description: 'Isolated exact candidate proof', version: 'old',
    artifact: { kind: 'archive', source: { type: 'github-release', repo: 'service-lasso/update-fixture', tag: 'old',
      api_base_url: `http://127.0.0.1:${releases.address().port}` },
      platforms: { default: { assetName: 'update.zip', archiveType: 'zip', command: 'node', args: ['runtime/update-fixture.mjs'] } } },
    updates: { mode: 'install', track: 'latest', runningService: 'require-stopped', installWindow: { start: '00:00', end: '00:00', timezone: 'UTC' } },
  });
  await mkdir(path.join(serviceRoot, '.state'), { recursive: true });
  await writeFile(path.join(serviceRoot, '.state/install.json'), JSON.stringify({ installed: true,
    artifact: { sourceType: 'github-release', repo: 'service-lasso/update-fixture', tag: 'old', assetName: 'update.zip', archivePath: 'active/old/update.zip' } }));
  const runtime = await startApiServer({ port: 0, ...root, autostart: false, mcpHttpIdentity: { env } });
  const token = (scopes = maintainerScopes, actor = 'maintainer') => new SignJWT({ client_id: 'update-client', scope: scopes })
    .setProtectedHeader({ alg: 'RS256', kid: 'update-2372' }).setIssuer(env.SERVICE_LASSO_MCP_OAUTH_ISSUER)
    .setAudience(env.SERVICE_LASSO_MCP_OAUTH_AUDIENCE).setSubject(actor).setIssuedAt().setExpirationTime('5m').sign(privateKey);
  const credential = await token();
  const request = async (suffix, body, authorization = credential) => {
    const response = await fetch(runtime.url + suffix, { headers: { authorization: `Bearer ${authorization}`,
      ...(body === undefined ? {} : { 'content-type': 'application/json' }) },
      ...(body === undefined ? {} : { method: 'POST', body: JSON.stringify(body) }) });
    return { status: response.status, body: await response.json() };
  };
  const settle = async operation => {
    for (let attempt = 0; attempt < 200; attempt++) {
      const readback = await request(`/api/operator/v2/operations/${operation.operationId}`);
      assert.equal(readback.status, 200, JSON.stringify(readback.body));
      const value = readback.body.data.operation;
      if (['succeeded', 'failed', 'skipped', 'cancelled'].includes(value.status)) return value;
      await new Promise(resolve => setTimeout(resolve, 20));
    }
    assert.fail('isolated operation did not settle');
  };
  const preview = form => ({ actionId: 'update_install', definitionRevision: form.definitionRevision,
    expectedRevision: form.expectedRevision, input: { candidateId: form.candidateId } });
  const execution = (plan, idempotencyKey) => ({ planId: plan.planId, expectedRevision: plan.expectedRevision,
    confirmationId: plan.confirmation.id, confirmationResponse: plan.confirmation.phraseKey, idempotencyKey });
  return { ...root, runtime, serviceRoot, request, token, settle, preview, execution, downloads: () => downloads,
    close: async () => { await runtime.stop(); releases.closeAllConnections(); await new Promise(resolve => releases.close(resolve));
      await rm(root.tempRoot, { recursive: true, force: true }); resetLifecycleState(); } };
}

test('U1/U2/P1 exact update candidate uses maintainer guard, stale refusal, durable execution and exact replay', async () => {
  const f = await fixture();
  try {
    const missing = (await f.request(route + '/update-form')).body.data;
    assert.equal(missing.availability.available, false);
    assert.equal(missing.candidateId, null);
    const grants = (await f.request(route + '/lifecycle-availability')).body.data;
    assert.equal(grants.capabilities.length, 8, 'closed clients retain the existing lifecycle grammar');
    const download = await f.request(route + '/preview', { actionId: 'update_download', definitionRevision: grants.definitionRevision, expectedRevision: grants.definitionRevision });
    assert.equal(download.status, 200);
    const acceptedDownload = await f.request(route + '/execute', f.execution(download.body.data, 'download-2372'));
    assert.equal(acceptedDownload.status, 200);
    assert.equal((await f.settle(acceptedDownload.body.data.operation)).status, 'succeeded');
    assert.equal(f.downloads(), 1);
    const form = (await f.request(route + '/update-form')).body.data;
    assert.equal(form.availability.available, true);
    assert.equal(form.candidateId, 'new');
    assert.match(form.expectedRevision, /^update-install-[a-f0-9]{64}$/);
    assert.notEqual(form.expectedRevision, form.definitionRevision);
    assert.deepEqual(Object.keys(form).sort(), ['availability', 'candidateId', 'checkStatus', 'definitionRevision', 'expectedRevision', 'mode', 'runningService', 'serviceId']);
    const observer = await f.token('service-lasso:read');
    const operator = await f.token('service-lasso:read service-lasso:lifecycle:write');
    for (const credential of [observer, operator]) {
      const deniedForm = await f.request(route + '/update-form', undefined, credential);
      assert.equal(deniedForm.status, 200);
      assert.equal(deniedForm.body.data.availability.reasonCode, 'permission_denied');
      assert.equal(deniedForm.body.data.expectedRevision, null);
      assert.equal((await f.request(route + '/preview', f.preview(form), credential)).status, 403);
    }
    for (const body of [
      { ...f.preview(form), input: { candidateId: 'other' } },
      { ...f.preview(form), definitionRevision: 'stale' },
      { ...f.preview(form), expectedRevision: form.definitionRevision },
    ]) assert.equal((await f.request(route + '/preview', body)).status, 409);
    for (const body of [
      { ...f.preview(form), input: { candidateId: 'new', force: true } },
      { ...f.preview(form), force: true },
    ]) assert.equal((await f.request(route + '/preview', body)).status, 400);

    const updatesPath = path.join(f.serviceRoot, '.state/updates.json');
    const state = await readFile(updatesPath, 'utf8');
    const parsed = JSON.parse(state);
    const archivePath = parsed.downloadedCandidate.archivePath;
    const archive = await readFile(archivePath);
    const manifestPath = path.join(f.serviceRoot, 'service.json');
    const manifest = await readFile(manifestPath, 'utf8');
    let staleIndex = 0;
    for (const mutation of [
      async () => writeFile(archivePath, Buffer.concat([archive, Buffer.from('changed')])),
      async () => writeFile(updatesPath, JSON.stringify({ ...parsed, downloadedCandidate: { ...parsed.downloadedCandidate, tag: 'other' } })),
      async () => writeFile(manifestPath, JSON.stringify({ ...JSON.parse(manifest), description: 'changed definition' })),
    ]) {
      const plan = await f.request(route + '/preview', f.preview(form));
      assert.equal(plan.status, 200);
      await mutation();
      const refused = await f.request(route + '/execute', f.execution(plan.body.data, `stale-update-${staleIndex++}`));
      assert.equal(refused.status, 409, `mutation ${staleIndex}: ${JSON.stringify(refused.body)}`);
      await writeFile(archivePath, archive); await writeFile(updatesPath, state); await writeFile(manifestPath, manifest);
    }
    await writeFile(updatesPath, JSON.stringify({ ...parsed, downloadedCandidate: { ...parsed.downloadedCandidate, tag: 'not\u202erepresentable' } }));
    const unsupported = (await f.request(route + '/update-form')).body.data;
    assert.equal(unsupported.availability.available, false);
    assert.equal(unsupported.candidateId, null);
    await writeFile(updatesPath, state);

    const plan = (await f.request(route + '/preview', f.preview(form))).body.data;
    const execute = f.execution(plan, 'install-2372');
    const foreign = await f.token(maintainerScopes, 'another-maintainer');
    assert.equal((await f.request(route + '/execute', execute, foreign)).status, 409);
    assert.equal((await f.request(route + '/execute', { ...execute, planId: 'wrong-plan' })).status, 409);
    const accepted = await f.request(route + '/execute', execute);
    assert.equal(accepted.status, 200);
    const operation = await f.settle(accepted.body.data.operation);
    assert.equal(operation.status, 'succeeded');
    const installed = (await f.request('/api/operator/v2/installed')).body.data.rows.find(row => row.serviceId === 'update-fixture');
    assert.equal(installed.installedVersion, form.candidateId);
    const replay = await f.request(route + '/execute', execute);
    assert.equal(replay.status, 200);
    assert.equal(replay.body.data.operation.operationId, operation.operationId);
    assert.equal((await f.request(route + '/execute', { ...execute, expectedRevision: 'changed' })).status, 409);
    assert.equal(f.downloads(), 1, 'install and replay must use the confirmed downloaded archive');
    assert.equal((await f.request(route + '/update-form')).body.data.availability.available, false);
    assert.doesNotMatch(JSON.stringify([form, plan, accepted, replay]), /archivePath|extractedPath|127\.0\.0\.1|PRIVATE_/);
  } finally { await f.close(); }
});
