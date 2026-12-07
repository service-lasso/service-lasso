import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { mkdtemp, mkdir, realpath, readFile, writeFile, rename } from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import { startApiServer } from '../dist/server/index.js';
import { PTY_HELPER_RELEASE } from './pty-helper-release.mjs';
import { ensureTestSecretsBrokerReady } from '../tests/test-helpers.js';
import { writeLocalOperatorAuthState, acknowledgeLocalOperatorFirstRun } from '../dist/runtime/auth/local-auth-store.js';
import { requestLocalTuiSession } from '../dist/runtime/auth/local-tui-session.js';
import { OperatorTerminalLeases } from '../dist/server/operator-v2-terminal.js';
import { attachTerminalSession, inspectTerminalSession, hasManagedProcess, readOperatorTerminalSnapshot, readTerminalOutput } from '../dist/runtime/execution/supervisor.js';

// This owned proof covers both direct lease ownership and the real v2 HTTP
// contract. Echo bytes come from its pinned published binary; geometry and ring
// fixtures run under the same checksum-verified native PTY helper.
const helperPath = process.env.SERVICE_LASSO_PTY_HELPER;
assert.ok(helperPath, 'An explicit published native PTY helper is required for this proof.');
const helperPin = PTY_HELPER_RELEASE.assets.find(asset => asset.platform === `${process.platform}-${process.arch}`);
assert.ok(helperPin, 'The native proof platform must have a pinned helper.');
const helperSha256 = createHash('sha256').update(await readFile(helperPath)).digest('hex');
assert.equal(helperSha256, helperPin.sha256, 'Published helper checksum differs.');
const root = await mkdtemp(path.join(os.tmpdir(), 'service-lasso-v2-terminal-'));
const serviceId = 'echo-v2-terminal';
const servicesRoot = path.join(root, 'services');
const serviceRoot = path.join(servicesRoot, serviceId);
await mkdir(serviceRoot, { recursive: true });
const prior = new Map(['SERVICE_LASSO_INSTANCE_REGISTRY_PATH', 'SERVICE_LASSO_HOST_PORT_REGISTRY_PATH'].map(key => [key, process.env[key]]));
process.env.SERVICE_LASSO_INSTANCE_REGISTRY_PATH = path.join(root, 'instances.json');
process.env.SERVICE_LASSO_HOST_PORT_REGISTRY_PATH = path.join(root, 'ports.json');
const source = { type: 'github-release', repo: 'service-lasso/lasso-echoservice', tag: '2026.10.28-75d046b' };
const assets = {
  linux: { assetName: 'echo-service-linux.tar.gz', archiveType: 'tar.gz', args: ['-tui'], command: './echo-service', sha256: '1ef3c0e61e7450d3eadfbbb62e87ecd50693b964b82e304fae014ce93425b078' },
  darwin: { assetName: 'echo-service-darwin.tar.gz', archiveType: 'tar.gz', args: ['-tui'], command: './echo-service', sha256: '26a1434df861ca1de0a403f2d74dfda70d9b685cc1cce089716f534828230cd1' },
  win32: { assetName: 'echo-service-win32.zip', archiveType: 'zip', args: ['-tui'], command: './echo-service.exe', sha256: '866a633a0d2c6e95a095a72db39f5b86504f4ae48fe925452def03a7c3a48481' },
};
await writeFile(path.join(serviceRoot, 'service.json'), JSON.stringify({ id: serviceId, name: 'Echo terminal native proof', description: 'Owned published native terminal acceptance fixture.', version: '0.1.0', enabled: true, autostart: false,
  terminal: { enabled: true, rows: 32, cols: 120 }, args: ['-tui'],
  env: { ECHO_PORT: '0', ECHO_HTTP_HEALTH_PORT: '0', ECHO_TCP_PORT: '0', ECHO_FASTCGI_PORT: '0', ECHO_LOG_PATH: '${SERVICE_ROOT}/runtime/echo.log', ECHO_STATE_PATH: '${SERVICE_ROOT}/runtime/state.json', ECHO_DB_PATH: '${SERVICE_ROOT}/runtime/echo.sqlite' },
  artifact: { kind: 'archive', source, platforms: assets }, healthchecks: [{ id: 'process-health', type: 'process' }],
}));
const ringId = 'terminal-ring-proof';
const ringRoot = path.join(servicesRoot, ringId);
await mkdir(ringRoot);
await writeFile(path.join(ringRoot, 'ring.mjs'), `process.stdin.setRawMode(true);process.stdin.resume();const ready=new Promise(resolve=>process.stdout.write('x'.repeat(400000)+'RING_END',resolve));process.stdin.on('data',bytes=>{if(bytes.includes(113))ready.then(()=>process.stdout.write('FINAL_FRAME',()=>process.exit(0)))});`);
await writeFile(path.join(ringRoot, 'service.json'), JSON.stringify({ id: ringId, name: 'Terminal ring proof', description: 'Owned bounded native stream fixture.', version: '0.1.0', enabled: true, autostart: false,
  executable: process.execPath, args: [path.join(ringRoot, 'ring.mjs')], terminal: { enabled: true } }));
const geometryId = 'terminal-geometry-proof';
const geometryRoot = path.join(servicesRoot, geometryId);
await mkdir(geometryRoot);
await writeFile(path.join(geometryRoot, 'geometry.mjs'), `process.stdin.setRawMode(true);process.stdin.resume();const geometry=()=>process.stdout.write('GEOMETRY:'+process.stdout.columns+'x'+process.stdout.rows+';');process.stdout.on('resize',geometry);process.stdin.on('data',bytes=>{if(bytes.includes(103))geometry();if(bytes.includes(113))process.stdout.write('GEOMETRY_FINAL',()=>process.exit(0))});geometry();`);
await writeFile(path.join(geometryRoot, 'service.json'), JSON.stringify({ id: geometryId, name: 'Native geometry proof', description: 'Owned actual child terminal geometry proof.', version: '0.1.0', enabled: true, autostart: false,
  executable: process.execPath, args: [path.join(geometryRoot, 'geometry.mjs')], terminal: { enabled: true, rows: 32, cols: 120 } }));
const runtime = await startApiServer({ port: 0, servicesRoot, workspaceRoot: path.join(root, 'workspace'), noAutostart: true });
const ownership = { workspaceRoot: await realpath(path.join(root, "workspace")), canonicalServicesRoot: await realpath(servicesRoot), generation: runtime.generationId };
const leases = new OperatorTerminalLeases(undefined, Date.now, ownership);
let identity = { actorId: 'native-proof', clientId: 'native-proof', serviceId, generation: runtime.generationId };
const checks = [];
let nativeAuth = {};
let raw = '', cursor = 0;
const record = (name, detail = {}) => { checks.push({ name, pass: true, ...detail }); console.log(JSON.stringify(checks.at(-1))); };
async function lifecycle(action, target = serviceId) {
  const response = await fetch(`${runtime.url}/api/services/${target}/${action}`, { method: 'POST', headers: { 'content-type': 'application/json', ...nativeAuth }, body: JSON.stringify({ confirm: true }) });
  assert.equal(response.status, 200, `${action} failed`);
  const result = await response.json(); assert.notEqual(result.result?.ok, false, `${action} did not succeed`);
}
async function wait(predicate, label) {
  const deadline = Date.now() + 25_000;
  while (Date.now() < deadline) { if (await predicate()) return; await new Promise(resolve => setTimeout(resolve, 100)); }
  throw new Error(`Native terminal checkpoint failed: ${label}`);
}
let reader;
function poll() {
  const page = leases.output(identity, reader.leaseToken, cursor);
  for (const frame of page.frames) raw += Buffer.from(frame.dataBase64Parts.join(''), 'base64').toString('utf8');
  cursor = page.sequence;
  assert.ok(page.frames.every(frame => frame.dataBase64Parts.every(part => part.length <= 4096)));
  assert.ok(page.frames.length <= 16); assert.ok(page.frames.reduce((sum, frame) => sum + Buffer.from(frame.dataBase64Parts.join(''), 'base64').length, 0) <= 65_536);
  return page;
}
try {
  await lifecycle('install'); await lifecycle('config'); await lifecycle('start');
  reader = leases.attach(identity);
  for (const foreignOwnership of [{ ...ownership, workspaceRoot: path.join(root, 'foreign-workspace') }, { ...ownership, generation: 'foreign-runtime' }]) {
    const foreign = new OperatorTerminalLeases(undefined, Date.now, foreignOwnership);
    assert.throws(() => foreign.attach({ ...identity, generation: foreignOwnership.generation }), error => error.code === 'dependency_blocked');
  }
  assert.throws(() => new OperatorTerminalLeases().attach(identity), error => error.code === 'dependency_blocked');
  record('native-process-owner-provenance-denial');
  await wait(() => { poll(); return raw.includes('Echo Service TUI') && raw.includes('recent events'); }, 'published dashboard');
  record('published-dashboard');
  assert.throws(() => leases.input(identity, reader.leaseToken, null, { dataBase64: 'ZQ==' }), error => error.code === 'permission_denied');
  assert.throws(() => leases.resize(identity, reader.leaseToken, null, { rows: 24, cols: 80 }), error => error.code === 'permission_denied');
  record('read-only-denial');
  const preview = leases.preview(identity, reader.leaseToken);
  const control = leases.enable(identity, reader.leaseToken, { planId: preview.planId, confirmationId: preview.confirmation.id, confirmationResponse: preview.confirmation.phraseKey });
  assert.equal(attachTerminalSession(serviceId).code, 'controlled');
  record('exclusive-confirmed-control');
  leases.input(identity, reader.leaseToken, control.controllerToken, { dataBase64: 'ZQ==' });
  await wait(() => { poll(); return raw.includes('tui-echo'); }, 'real e event'); record('real-input-event');
  leases.resize(identity, reader.leaseToken, control.controllerToken, { rows: 24, cols: 80 });
  assert.equal(inspectTerminalSession(serviceId).cols, 80); record('resize-80x24');
  leases.resize(identity, reader.leaseToken, control.controllerToken, { rows: 32, cols: 120 });
  assert.equal(inspectTerminalSession(serviceId).cols, 120); record('resize-120x32');
  leases.input(identity, reader.leaseToken, control.controllerToken, { dataBase64: 'cQ==' });
  await wait(() => !hasManagedProcess(serviceId), 'clean q exit');
  const final = poll(); assert.equal(final.closed, true); record('closed-final-output');
  const priorReader = reader;
  await lifecycle('start');
  assert.throws(() => leases.output(identity, priorReader.leaseToken, 0), error => error.code === 'permission_denied');
  reader = leases.attach(identity); assert.notEqual(reader.sessionId, control.sessionId);
  assert.throws(() => leases.input(identity, reader.leaseToken, control.controllerToken, { dataBase64: 'ZQ==' }), error => error.code === 'permission_denied');
  leases.detach(identity, reader.leaseToken); reader = null;
  assert.equal(hasManagedProcess(serviceId), true); record('replacement-revocation-and-detach');
  await lifecycle('stop'); assert.equal(hasManagedProcess(serviceId), false); record('owned-process-shutdown');
  const readOnlyManifest = JSON.parse(await readFile(path.join(serviceRoot, 'service.json'), 'utf8'));
  readOnlyManifest.terminal.readOnly = true;
  await writeFile(path.join(serviceRoot, 'service.json'), JSON.stringify(readOnlyManifest));
  await lifecycle('start');
  reader = leases.attach(identity);
  assert.throws(() => leases.preview(identity, reader.leaseToken), error => error.code === 'permission_denied');
  assert.throws(() => leases.input(identity, reader.leaseToken, control.controllerToken, { dataBase64: 'ZQ==' }), error => error.code === 'permission_denied');
  leases.detach(identity, reader.leaseToken); reader = null;
  await lifecycle('stop');
  record('native-manifest-read-only-denial');

  // The controlled Broker bootstrap proves readiness/ack admission, not native
  // encrypted Broker qualification. The actual terminal and OS-private socket
  // paths below remain production code, with no admin-token transfer.
  if (process.platform === 'linux') {
    const binding = { workspaceRoot: path.join(root, 'workspace'), servicesRoot, generationId: runtime.generationId, origin: new URL(runtime.url).origin };
    await assert.rejects(requestLocalTuiSession(binding));
    await ensureTestSecretsBrokerReady(binding.workspaceRoot);
    await writeLocalOperatorAuthState(binding.workspaceRoot, { token: 'native-fixture-admin-not-transferred', password: 'native-fixture-password', credentialsAcknowledged: false });
    await assert.rejects(requestLocalTuiSession(binding));
    await acknowledgeLocalOperatorFirstRun(binding.workspaceRoot);
    const privateToken = await requestLocalTuiSession(binding);
    assert.notEqual(privateToken, 'native-fixture-admin-not-transferred');
    nativeAuth = { authorization: `Bearer ${privateToken}` };
  }
  // Exercise the actual closed HTTP contract independently of the direct owner proof.
  readOnlyManifest.terminal.readOnly = false;
  await writeFile(path.join(serviceRoot, 'service.json'), JSON.stringify(readOnlyManifest));
  await lifecycle('start');
  let httpReader, httpControl, httpCursor = 0, httpRaw = '';
  async function terminalHttp(operation = '', body, target = serviceId, expected = 200, extra = {}) {
    const response = await fetch(`${runtime.url}/api/operator/v2/services/${target}/terminal${operation}`, {
      method: body === undefined ? 'GET' : 'POST', headers: { 'content-type': 'application/json', ...nativeAuth,
        ...(httpReader ? { 'x-service-lasso-terminal-viewer': httpReader.leaseToken } : {}),
        ...(httpControl && ['/input', '/resize'].includes(operation) ? { 'x-service-lasso-terminal-controller': httpControl.controllerToken } : {}), ...extra },
      ...(body === undefined ? {} : { body: JSON.stringify(body) }) });
    assert.equal(response.status, expected, 'Closed native HTTP contract returned an unexpected status.');
    const envelope = await response.json(); assert.equal(envelope.contractVersion, 'service-lasso-operator.v2');
    return expected === 200 ? envelope.data : envelope.error;
  }
  async function httpPoll(target = serviceId) {
    const page = await terminalHttp(`/output?after=${httpCursor}`, undefined, target);
    for (const frame of page.frames) httpRaw += Buffer.from(frame.dataBase64Parts.join(''), 'base64').toString('utf8');
    assert.ok(page.frames.every(frame => frame.dataBase64Parts.every(part => part.length <= 4096)));
    assert.ok(page.frames.reduce((n, frame) => n + Buffer.from(frame.dataBase64Parts.join(''), 'base64').length, 0) <= 65_536);
    httpCursor = page.sequence; return page;
  }
  httpReader = await terminalHttp('/attach', {});
  if (process.platform === 'linux') {
    for (const extra of [{ forwarded: 'for=127.0.0.1' }, { 'x-service-lasso-proxy': 'serviceadmin' }, { 'x-service-lasso-unrelated': 'no' }]) {
      const refused = await terminalHttp('/output?after=0', undefined, serviceId, 403, extra);
      assert.equal(refused.code, 'permission_denied');
    }
    assert.equal((await terminalHttp('/output?after=0', undefined, serviceId, 403, { authorization: 'Bearer invalid-fixture-session' })).code, 'permission_denied');
    assert.equal((await terminalHttp('/output?after=0', undefined, serviceId, 403, { 'x-service-lasso-terminal-controller': 'extraneous-controller' })).code, 'permission_denied');
    record('native-http-private-session-header-boundaries');
  }

  await wait(async () => { await httpPoll(); return httpRaw.includes('Echo Service TUI'); }, 'HTTP published dashboard');
  assert.equal((await terminalHttp('/input', { dataBase64: 'ZQ==' }, serviceId, 403)).code, 'permission_denied');
  let httpPreview = await terminalHttp('/input/preview', {});
  assert.equal((await terminalHttp('/input/enable', { planId: httpPreview.planId, confirmationId: httpPreview.confirmation.id, confirmationResponse: 'WRONG' }, serviceId, 409)).code, 'confirmation_required');
  httpControl = await terminalHttp('/input/enable', { planId: httpPreview.planId, confirmationId: httpPreview.confirmation.id, confirmationResponse: httpPreview.confirmation.phraseKey });
  assert.equal((await terminalHttp('/input/enable', { planId: httpPreview.planId, confirmationId: httpPreview.confirmation.id, confirmationResponse: httpPreview.confirmation.phraseKey }, serviceId, 409)).code, 'confirmation_required');
  await terminalHttp('/input', { dataBase64: 'ZQ==' });
  await wait(async () => { await httpPoll(); return httpRaw.includes('tui-echo'); }, 'HTTP real e input');
  const admittedManifest = path.join(serviceRoot, 'service.json');
  await rename(admittedManifest, `${admittedManifest}.unavailable`);
  try { assert.equal((await terminalHttp('/input', { dataBase64: 'ZQ==' }, serviceId, 503)).code, 'source_unavailable'); }
  finally { await rename(`${admittedManifest}.unavailable`, admittedManifest); }
  assert.equal((await terminalHttp('/input', { dataBase64: 'ZQ==' }, serviceId, 403)).code, 'permission_denied');
  httpPreview = await terminalHttp('/input/preview', {});
  httpControl = await terminalHttp('/input/enable', { planId: httpPreview.planId, confirmationId: httpPreview.confirmation.id, confirmationResponse: httpPreview.confirmation.phraseKey });
  await terminalHttp('/input/disable', {}); httpControl = null;
  assert.equal((await terminalHttp('/input', { dataBase64: 'cQ==' }, serviceId, 403)).code, 'permission_denied');
  assert.equal(hasManagedProcess(serviceId), true);
  await terminalHttp('/detach', {});
  assert.equal((await terminalHttp('/output?after=0', undefined, serviceId, 403)).code, 'permission_denied');
  httpReader = null; await lifecycle('stop');
  record('native-http-echo-confirmed-input-disable-detach');

  await lifecycle('install', geometryId); await lifecycle('config', geometryId); await lifecycle('start', geometryId);
  httpReader = await terminalHttp('/attach', {}, geometryId); httpCursor = 0; httpRaw = '';
  httpPreview = await terminalHttp('/input/preview', {}, geometryId);
  httpControl = await terminalHttp('/input/enable', { planId: httpPreview.planId, confirmationId: httpPreview.confirmation.id, confirmationResponse: httpPreview.confirmation.phraseKey }, geometryId);
  for (const [cols, rows] of [[80, 24], [120, 32]]) {
    const beforeResize = httpRaw.length;
    await terminalHttp('/resize', { cols, rows }, geometryId);
    await terminalHttp('/input', { dataBase64: 'Zw==' }, geometryId);
    await wait(async () => { await httpPoll(geometryId); return httpRaw.slice(beforeResize).includes(`GEOMETRY:${cols}x${rows};`); }, 'observed child geometry');
  }
  await terminalHttp('/input', { dataBase64: 'cQ==' }, geometryId);
  await wait(() => !hasManagedProcess(geometryId), 'HTTP native clean exit');
  await wait(async () => { const page = await httpPoll(geometryId); return page.closed && httpRaw.includes('GEOMETRY_FINAL') && page.sequence === page.latestSequence; }, 'HTTP final native frames');
  await terminalHttp('/detach', {}, geometryId); httpReader = null; httpControl = null;
  record('native-http-observed-geometry-final-frames');

  await lifecycle('install', ringId); await lifecycle('config', ringId); await lifecycle('start', ringId);
  identity = { ...identity, serviceId: ringId };
  cursor = 0; raw = '';
  reader = leases.attach(identity);
  await wait(() => readOperatorTerminalSnapshot(ringId).retainedStart > 1, 'actual ring eviction readiness');
  assert.deepEqual(readOperatorTerminalSnapshot(ringId).frames, []);
  const first = poll(); assert.equal(first.gap, true); assert.ok(first.retainedStart > 1);
  assert.ok(Buffer.byteLength(raw) <= 65536);
  record('ring-gap-and-bounded-continuation');
  const ringPreview = leases.preview(identity, reader.leaseToken);
  const ringControl = leases.enable(identity, reader.leaseToken, { planId: ringPreview.planId, confirmationId: ringPreview.confirmation.id, confirmationResponse: ringPreview.confirmation.phraseKey });
  leases.input(identity, reader.leaseToken, ringControl.controllerToken, { dataBase64: 'cQ==' });
  await wait(() => !hasManagedProcess(ringId), 'ring clean exit');
  let finalPage;
  do { finalPage = poll(); assert.equal(finalPage.closed, true); } while (cursor < finalPage.latestSequence);
  assert.ok(raw.includes('RING_END'));
  assert.ok(raw.includes('FINAL_FRAME'));
  assert.equal(leases.output(identity, reader.leaseToken, cursor).closed, true);
  leases.detach(identity, reader.leaseToken); reader = null;
  record('ring-final-frame-and-clean-exit');
  await lifecycle('start', ringId);
  reader = leases.attach(identity);
  await wait(() => Buffer.from(readTerminalOutput(ringId, 0).data, 'base64').includes(Buffer.from('RING_END')), 'complete second ring output');
  const actualNow = Date.now;
  try { Date.now = () => actualNow() + 16 * 60_000; readTerminalOutput(ringId, 0); }
  finally { Date.now = actualNow; }
  const emptyGap = leases.output(identity, reader.leaseToken, 0);
  assert.equal(emptyGap.gap, true); assert.deepEqual(emptyGap.frames, []);
  assert.equal(emptyGap.sequence, emptyGap.latestSequence);
  assert.ok(emptyGap.sequence > 0);
  leases.detach(identity, reader.leaseToken); reader = null;
  await lifecycle('stop', ringId);
  record('controlled-clock-real-empty-gap-advances');


} finally {
  leases.dispose();
  await runtime.stop();
  for (const [key, value] of prior) { if (value === undefined) delete process.env[key]; else process.env[key] = value; }
  const receipt = { helperSha256, source: source.tag, platform: process.platform, checks, terminalOutputSha256: createHash('sha256').update(raw).digest('hex'), outputBytes: Buffer.byteLength(raw) };
  await writeFile(path.join(root, 'receipt.json'), JSON.stringify(receipt, null, 2));
  console.log(JSON.stringify({ evidenceRoot: root, checks: checks.length }));
}
