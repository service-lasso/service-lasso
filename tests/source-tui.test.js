import test from 'node:test';
import assert from 'node:assert/strict';
import { mkdtemp, rm } from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import { launchSourceTui, tuiArguments, tuiRepository, execute } from '../scripts/source-tui.mjs';

const sha = 'a'.repeat(40);
async function fixture(t) {
  const root = await mkdtemp(path.join(os.tmpdir(), 'live-tui-'));
  t.after(() => rm(root, { recursive: true, force: true }));
  const calls = [];
  const invoke = async (command, args, options) => {
    calls.push({ command, args, options });
    if (command === 'cargo') {
      const name = 'service-lasso-tui-rs';
      const executable = path.join(args.at(-1), options.env.CARGO_BUILD_TARGET || '', 'release', name + (process.platform === 'win32' ? '.exe' : ''));
      return JSON.stringify({ reason: 'compiler-artifact', target: { name, kind: ['bin'] }, executable });
    }
    if (args.includes('--show-toplevel')) return path.join(root, 'local');
    return args.includes('rev-parse') ? sha : '';
  };
  return { root, calls, invoke, api: 'http://127.0.0.1:19999', flags: [], environment: {}, report() {} };
}
test('every default launch fetches official develop then builds and runs exact source', async t => {
  const f = await fixture(t);
  await launchSourceTui(f);
  await launchSourceTui(f);
  const fetches = f.calls.filter(c => c.args.includes('fetch'));
  assert.equal(fetches.length, 2);
  assert.deepEqual(fetches[0].args.slice(-4), ['--no-tags', '--depth=1', tuiRepository, 'refs/heads/develop']);
  assert.ok(f.calls.find(c => c.args.includes('checkout')).args.includes('FETCH_HEAD'));
  const builds = f.calls.filter(c => c.command === 'cargo');
  assert.equal(builds.length, 2);
  assert.notEqual(builds[0].options.cwd, builds[1].options.cwd);
  const target = path.join(f.root, '.operator-tools', 'live-tui', 'rust', sha);
  for (const build of builds) {
    assert.equal(path.basename(build.options.cwd), 'rust');
    assert.deepEqual(build.args, ['build', '--locked', '--release', '--bin', 'service-lasso-tui-rs', '--message-format=json-render-diagnostics', '--target-dir', target]);
  }
  assert.equal(f.calls.at(-1).command, path.join(target, 'release', 'service-lasso-tui-rs' + (process.platform === 'win32' ? '.exe' : '')));
  assert.deepEqual(f.calls.at(-1).args, ['--api', f.api]);
});
test('explicit Go launch retains the old build and interactive sign-in', async t => {
  const f = await fixture(t);
  f.client = 'go';
  await launchSourceTui(f);
  const build = f.calls.find(c => c.command === 'go');
  assert.equal(path.basename(build.options.cwd), 'source');
  assert.equal(build.options.env.GOWORK, 'off');
  assert.ok(build.args.includes('-mod=readonly'));
  assert.deepEqual(f.calls.at(-1).args, ['--api', f.api, '--connect']);
});
test('explicit local Go root preserves edits without fetch or checkout', async t => {
  const f = await fixture(t);
  f.client = 'go';
  f.environment = { SERVICE_LASSO_TUI_SOURCE: 'local', SERVICE_LASSO_API_TOKEN: 'test-only' };
  f.flags = ['--theme', 'high-contrast'];
  await launchSourceTui(f);
  assert.equal(f.calls.some(c => c.args.includes('fetch') || c.args.includes('checkout')), false);
  assert.equal(f.calls.find(c => c.command === 'go').options.cwd, path.join(f.root, 'local'));
  assert.deepEqual(f.calls.at(-1).args, [...f.flags, '--api', f.api]);
});
test('fetch and build failures stop before execution with no release fallback', async t => {
  for (const failure of ['fetch', 'build']) {
    const f = await fixture(t);
    const original = f.invoke;
    f.invoke = async (command, args, options) => {
      if (args.includes(failure)) throw new Error('controlled failure');
      return original(command, args, options);
    };
    await assert.rejects(launchSourceTui(f), /controlled failure/);
    assert.ok(f.calls.every(c => ['git', 'cargo'].includes(c.command)));
  }
});
test('explicit targets, credential selection and argv remain intact', () => {
  const flags = ['--profile=remote', '--token-env', 'CUSTOM', 'literal;$(no-shell)'];
  assert.deepEqual(tuiArguments(flags, {}, 'http://localhost'), flags);
  assert.deepEqual(tuiArguments(['--version'], {}, 'http://localhost'), ['--version', '--api', 'http://localhost']);
  assert.deepEqual(tuiArguments([], { SERVICE_LASSO_API_URL: 'https://remote', SERVICE_LASSO_API_TOKEN_ENV: 'CUSTOM', CUSTOM: 'test' }, 'http://localhost'), []);
});
test('child unsuccessful exit is retained', async () => {
  await assert.rejects(execute(process.execPath, ['-e', 'process.exit(7)']), error => error.exitCode === 7);
});
test('only successful canonical source launch receives ordinary broker preparation', async t => {
  const f = await fixture(t);
  let prepared = 0;
  f.prepareEnvironment = async (args, env) => { prepared++; return { ...env, SERVICE_LASSO_API_TOKEN: 'controlled-session' }; };
  await launchSourceTui(f);
  assert.equal(prepared, 1);
  assert.equal(f.calls.at(-1).args.includes('--connect'), false);
  f.environment.SERVICE_LASSO_TUI_SOURCE = 'local';
  await launchSourceTui(f);
  assert.equal(prepared, 1);
  assert.equal(f.calls.at(-1).options.env.SERVICE_LASSO_API_TOKEN, undefined);
});
test('single-dash Go flags preserve explicit target and authentication', () => {
  for (const flags of [['-api=https://remote', '-token-env=CUSTOM'], ['-profile', 'remote', '-connect']]) {
    assert.deepEqual(tuiArguments(flags, {}, 'http://localhost'), flags);
  }
});

test('Rust local edits build privately and preserve explicit endpoint and credentials', async t => {
  const f = await fixture(t);
  f.environment = { SERVICE_LASSO_TUI_SOURCE: 'local', CUSTOM: 'test' };
  f.flags = ['--api', 'http://127.0.0.1:12345', '--token-env', 'CUSTOM', '--no-mouse'];
  await launchSourceTui(f);
  const build = f.calls.find(c => c.command === 'cargo');
  assert.equal(build.options.cwd, path.join(f.root, 'local', 'rust'));
  assert.ok(!build.args.at(-1).includes(sha));
  assert.equal(f.calls.some(c => c.args.includes('fetch') || c.args.includes('checkout')), false);
  assert.deepEqual(f.calls.at(-1).args, f.flags);
});
test('Rust never silently substitutes the local Core for a Go profile', async t => {
  const f = await fixture(t);
  await assert.rejects(launchSourceTui({ ...f, flags: ['--profile=remote'] }), /npm run tui:go/);
  await assert.rejects(launchSourceTui({ ...f, environment: { SERVICE_LASSO_CONNECTIONS_CONFIG: 'custom' } }), /npm run tui:go/);
  assert.equal(f.calls.length, 0);
});
test('Rust demo and explicit environment targets do not receive an injected API argument', async t => {
  const f = await fixture(t);
  await launchSourceTui({ ...f, flags: ['--demo'] });
  assert.deepEqual(f.calls.at(-1).args, ['--demo']);
  await launchSourceTui({ ...f, environment: { SERVICE_LASSO_API_URL: 'http://127.0.0.1:17884' } });
  assert.deepEqual(f.calls.at(-1).args, []);
});

test('Rust runs the reported target-specific artifact and never guesses a stale path', async t => {
  const f = await fixture(t);
  f.environment.CARGO_BUILD_TARGET = 'host-triple';
  await launchSourceTui(f);
  assert.equal(path.basename(path.dirname(path.dirname(f.calls.at(-1).command))), 'host-triple');
  let prepared = false;
  f.prepareEnvironment = () => { prepared = true; };
  const original = f.invoke;
  f.invoke = (cmd, args, options) => cmd === 'cargo' ? '{"reason":"build-finished"}' : original(cmd, args, options);
  await assert.rejects(launchSourceTui(f), /unique Rust TUI executable/);
  assert.equal(prepared, false);
});
