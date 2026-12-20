import test from 'node:test';
import path from 'node:path';
import assert from 'node:assert/strict';
import {
  stackInvocation, nodeSupported, messages, wrapperFlags,
  startFailureMessage, extractBlockers, serviceAdminUrlFromPlan,
} from '../scripts/source-stack.mjs';

test('source startup delegates baseline ownership with stable loopback defaults', () => {
  const { args, env } = stackInvocation('start', [], {});
  assert.equal(args[1], 'start');
  assert.equal(args[args.indexOf('--port') + 1], '17883');
  assert.equal(args.includes('--port-policy'), false);
  assert.equal(path.basename(args[args.indexOf('--workspace-root') + 1]), 'workspace');
  assert.equal(path.basename(args[args.indexOf('--services-root') + 1]), 'services');
  assert.equal(env.SERVICE_LASSO_HOST, '127.0.0.1');
});
test('stack invocation lets Core choose the default port policy unless asked', () => {
  assert.equal(stackInvocation('start', [], {}).args.includes('--port-policy'), false);
  assert.equal(stackInvocation('restart', [], {}).args.includes('--port-policy'), false);
  const explicit = stackInvocation('start', ['--port-policy', 'fixed'], {}).args;
  assert.equal(explicit[explicit.indexOf('--port-policy') + 1], 'fixed');
});
test('same custom workspace flows to status and shutdown without baseline startup', () => {
  const environment = { SERVICE_LASSO_WORKSPACE_ROOT: '/private/owned', SERVICE_LASSO_SERVICES_ROOT: '/private/catalog' };
  for (const [action, command] of [['stop', 'stop'], ['status', 'instance']]) {
    const { args } = stackInvocation(action, [], environment);
    assert.equal(args[1], command);
    assert.equal(args[args.indexOf('--workspace-root') + 1], environment.SERVICE_LASSO_WORKSPACE_ROOT);
    assert.equal(args.includes('--port'), false);
  }
});
test('explicit noautostart stays serve and flags can override defaults', () => {
  const { args } = stackInvocation('start', ['--noautostart', '--port', '18080'], {});
  assert.equal(args[1], 'serve');
  assert.deepEqual(args.slice(-3), ['--noautostart', '--port', '18080']);
  const restart = stackInvocation('restart', [], { SERVICE_LASSO_PORT: '19000' });
  assert.equal(restart.args[1], 'restart');
  assert.equal(restart.args[restart.args.indexOf('--port') + 1], '19000');
});

test('managed start and restart sample health by default while preserving opt-outs', () => {
  for (const action of ['start', 'restart']) {
    assert.equal(stackInvocation(action, [], {}).env.SERVICE_LASSO_MONITOR, '1');
    assert.equal(stackInvocation(action, [], { SERVICE_LASSO_MONITOR: '0' }).env.SERVICE_LASSO_MONITOR, '0');
  }
  for (const [action, flags] of [['start', ['--noautostart']], ['status', []], ['stop', []]]) {
    assert.equal(stackInvocation(action, flags, {}).env.SERVICE_LASSO_MONITOR, undefined);
    assert.equal(stackInvocation(action, flags, { SERVICE_LASSO_MONITOR: '0' }).env.SERVICE_LASSO_MONITOR, '0');
  }
});

test('node support requires major version 22 or newer', () => {
  assert.equal(nodeSupported('22.0.0'), true);
  assert.equal(nodeSupported('24.1.0'), true);
  assert.equal(nodeSupported('20.18.0'), false);
});

test('quick start messages point at the running-core setup and tui steps', () => {
  assert.match(messages.notRunning, /npm start/);
  const adminUrl = 'http://127.0.0.1:17700/';
  assert.match(messages.setup(adminUrl), /http:\/\/127\.0\.0\.1:17700\//);
  assert.doesNotMatch(messages.setup(undefined), /http/);

  const url = 'http://127.0.0.1:17883';
  const banner = messages.banner(url, true, false, adminUrl);
  assert.ok(banner.includes(url));
  assert.match(banner, /http:\/\/127\.0\.0\.1:17700\//);
  assert.match(banner, /npm run tui/);
  assert.equal(messages.banner(url, false, false, adminUrl).includes('17700'), false);
  assert.equal(messages.banner(url, true, false).includes('17700'), false);
  assert.match(messages.banner(url, true, false), /Service Admin/);
});

test('service admin URL comes from the resolved endpoint plan', () => {
  const plan = { endpoints: [
    { ownerType: 'runtime', ownerId: 'runtime-api', endpointId: 'http', selectors: { url: 'http://127.0.0.1:17883/' } },
    { ownerType: 'service', ownerId: '@serviceadmin', endpointId: 'ui', selectors: { url: 'tcp://127.0.0.1:19999/' } },
  ] };
  assert.equal(serviceAdminUrlFromPlan(plan), 'http://127.0.0.1:19999/');
  assert.equal(serviceAdminUrlFromPlan({ endpoints: [] }), undefined);
  assert.equal(serviceAdminUrlFromPlan(null), undefined);
  assert.equal(serviceAdminUrlFromPlan({ endpoints: [
    { ownerType: 'service', ownerId: '@serviceadmin', endpointId: 'ui', selectors: {} },
  ] }), undefined);
});

test('service admin URL prefers Core host and port and brackets IPv6 hosts', () => {
  const withSelectors = { endpoints: [
    { ownerType: 'service', ownerId: '@serviceadmin', endpointId: 'ui', selectors: {
      bind: '::1', host: '::1', port: 17700, url: 'tcp://[::1]:17700/',
    } },
  ] };
  assert.equal(serviceAdminUrlFromPlan(withSelectors), 'http://[::1]:17700/');

  const bareIpv6 = { endpoints: [
    { ownerType: 'service', ownerId: '@serviceadmin', endpointId: 'ui', selectors: { url: 'tcp://[::1]:17700/' } },
  ] };
  assert.equal(serviceAdminUrlFromPlan(bareIpv6), 'http://[::1]:17700/');

  const recordedPortWins = { endpoints: [
    { ownerType: 'service', ownerId: '@serviceadmin', endpointId: 'ui', selectors: {
      host: '127.0.0.1', port: 17701, url: 'tcp://127.0.0.1:19999/',
    } },
  ] };
  assert.equal(serviceAdminUrlFromPlan(recordedPortWins), 'http://127.0.0.1:17701/');
});

test('wrapper flags strip --verbose before Core and detect quiet opt-outs', () => {
  const verbose = wrapperFlags(['--verbose', '--port', '18080']);
  assert.equal(verbose.verbose, true);
  assert.equal(verbose.json, false);
  assert.deepEqual(verbose.core, ['--port', '18080']);

  const json = wrapperFlags(['--json']);
  assert.equal(json.verbose, false);
  assert.equal(json.json, true);
  assert.deepEqual(json.core, ['--json']);

  const defaultFlags = wrapperFlags(['--noautostart']);
  assert.equal(defaultFlags.verbose, false);
  assert.equal(defaultFlags.json, false);
  assert.deepEqual(defaultFlags.core, ['--noautostart']);

  assert.deepEqual(wrapperFlags(['--verbose=true', '--json']).core, ['--json']);
});

test('start failure messages prefer blockers then the log path', () => {
  const logPath = '/tmp/workspace/logs/npm-start.log';
  assert.equal(
    startFailureMessage({ output: 'service="x" reason=endpoint_allocation_conflict', logPath }),
    `Service Lasso could not start. Details are in ${logPath}.`,
  );
  assert.equal(
    startFailureMessage({ output: 'listen EADDRINUSE: address already in use', logPath }),
    `Service Lasso could not start. Details are in ${logPath}.`,
  );
  assert.equal(
    startFailureMessage({ output: '- blocker: vault not ready\n- blocker: second issue', logPath }),
    'Service Lasso could not start: vault not ready; second issue',
  );
  assert.equal(
    startFailureMessage({ output: '[service-lasso] CLI failed', logPath }),
    `Service Lasso could not start. Details are in ${logPath}.`,
  );
  assert.deepEqual(extractBlockers('- blocker: one\nnot a blocker\n- blocker: one'), ['one']);
});

test('messages never mention secrets', () => {
  const texts = [
    messages.node('20.18.0'),
    messages.notRunning,
    messages.setup('http://127.0.0.1:17700/'),
    messages.setup(undefined),
    messages.banner('http://127.0.0.1:17883', true, false, 'http://127.0.0.1:17700/'),
    messages.banner('http://127.0.0.1:17883', false, false),
  ];
  for (const text of texts) {
    assert.doesNotMatch(text, /token|password|credential/i);
  }
});
