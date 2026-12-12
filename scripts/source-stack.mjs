import { spawn } from 'node:child_process';
import { existsSync } from 'node:fs';
import { createServer } from 'node:net';
import path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const repositoryRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const builtCli = path.join(repositoryRoot, 'dist', 'cli.js');
const adminUrl = 'http://127.0.0.1:17700/';

// Delegate all process ownership, first-run, and baseline decisions to Core.
export function stackInvocation(action, flags = [], environment = process.env) {
  if (!['start', 'stop', 'restart', 'status'].includes(action)) {
    throw new Error(`Unknown stack action: ${action}`);
  }
  const command = action === 'status' ? 'instance'
    : action === 'start' && flags.includes('--noautostart') ? 'serve' : action;
  const args = [builtCli, command,
    '--services-root', environment.SERVICE_LASSO_SERVICES_ROOT || path.join(repositoryRoot, 'services'),
    '--workspace-root', environment.SERVICE_LASSO_WORKSPACE_ROOT || path.join(repositoryRoot, 'workspace')];
  if (['start', 'restart', 'serve'].includes(command)) {
    args.push('--port', environment.SERVICE_LASSO_PORT || '17883', '--port-policy', 'fixed');
  }
  args.push(...flags);
  const env = { ...environment, SERVICE_LASSO_HOST: environment.SERVICE_LASSO_HOST || '127.0.0.1' };
  if (['start', 'restart'].includes(command)) {
    env.SERVICE_LASSO_MONITOR = environment.SERVICE_LASSO_MONITOR ?? '1';
  }
  return { args, env };
}

// Plain-language messages for the from-source quick start. They never read or
// print credentials; they only report whether this checkout's Core is up and set up.
export const messages = {
  node: (version) => `Service Lasso needs Node.js 22 or newer (this is ${version}). Install it from https://nodejs.org and try again.`,
  notRunning: 'Service Lasso is not running yet. Run "npm start" in another terminal first, then try again.',
  setup: `Almost there: finish the one-time setup in your browser at ${adminUrl}, then run this again.`,
  portBusy: (port) => `Port ${port} is already used by another program. Close it, or start on another port: npm start -- --port 18080`,
  banner: (url, needsSetup, flagged) => [
    '',
    `  Service Lasso is running at ${url}`,
    ...(needsSetup ? [`  First time? Finish the one-time setup in your browser: ${adminUrl}`] : []),
    '  Open another terminal in this folder and run: npm run tui',
    '  Press Ctrl+C here to stop.',
    '',
  ].filter(line => !flagged || line).join('\n'),
};

export function nodeSupported(version = process.versions.node) {
  return Number(version.split('.')[0]) >= 22;
}

async function loadCore() {
  const load = (relative) => import(pathToFileURL(path.join(repositoryRoot, 'dist', relative)).href);
  const [config, registry, setup, auth] = await Promise.all([
    load('runtime/config.js'), load('runtime/instance/registry.js'),
    load('runtime/setup/first-run.js'), load('runtime/auth/local-auth-store.js'),
  ]);
  return { config, registry, setup, auth };
}

// Same discovery the installed TUI/CLI launcher uses for this checkout.
export async function checkoutState() {
  if (!existsSync(builtCli)) return { running: false };
  const core = await loadCore();
  const config = core.config.resolveRuntimeConfig();
  const lane = await core.registry.discoverRuntimeLane(config);
  if (lane.classification !== 'selected' || !lane.endpoint) return { running: false };
  const status = await core.setup.readRuntimeSetupStatus({ workspaceRoot: config.workspaceRoot });
  const state = await core.auth.readLocalOperatorAuthState(config.workspaceRoot);
  const ready = status.vault.ready && !status.setupMode && state?.credentialsAcknowledged === true;
  return { running: true, url: lane.endpoint, ready };
}

function portFree(port) {
  return new Promise(resolve => {
    const server = createServer();
    server.once('error', error => resolve(error.code !== 'EADDRINUSE'));
    server.listen(port, '127.0.0.1', () => server.close(() => resolve(true)));
  });
}

function hasFlag(flags, name) { return flags.some(flag => flag === name || flag.startsWith(name + '=')); }

function run(args, env) {
  const child = spawn(process.execPath, ['--enable-source-maps', ...args], {
    cwd: repositoryRoot, env, stdio: 'inherit',
  });
  // Also support stop signals sent to the wrapper alone, outside a terminal group.
  const forward = (signal) => { if (child.exitCode === null) child.kill(signal); };
  const interrupt = () => forward('SIGINT');
  const terminate = () => forward('SIGTERM');
  process.on('SIGINT', interrupt);
  process.on('SIGTERM', terminate);
  child.on('error', (error) => { console.error(error.message); process.exitCode = 1; });
  child.on('exit', (code, signal) => {
    process.removeListener('SIGINT', interrupt);
    process.removeListener('SIGTERM', terminate);
    process.exitCode = code ?? (signal ? 1 : 0);
  });
  return child;
}

// Prints the short next-steps banner once this checkout's Core is reachable.
async function announceWhenReady(child) {
  const deadline = Date.now() + 30 * 60_000;
  while (child.exitCode === null && Date.now() < deadline) {
    await new Promise(resolve => setTimeout(resolve, 1000).unref());
    const state = await checkoutState().catch(() => ({ running: false }));
    if (state.running && child.exitCode === null) {
      await new Promise(resolve => setTimeout(resolve, 1500).unref());
      if (child.exitCode === null) console.log(messages.banner(state.url, !state.ready, false));
      return;
    }
  }
}

async function main(action, flags) {
  if (!nodeSupported()) { console.error(messages.node(process.version)); process.exitCode = 1; return; }
  if (action === 'check') return;
  if (action === 'tui' || action === 'cli') {
    const state = await checkoutState().catch(() => ({ running: false }));
    if (!state.running) { console.error(messages.notRunning); process.exitCode = 1; return; }
    if (!state.ready) { console.error(messages.setup); process.exitCode = 1; return; }
    // Same launcher as a packaged install: the pinned, checksum-verified client
    // attaches to the running Core through Core's local session.
    run([builtCli, action, ...flags], process.env);
    return;
  }
  const invocation = stackInvocation(action, flags);
  if (action === 'start' || action === 'restart') {
    const portIndex = invocation.args.lastIndexOf('--port');
    const port = Number(invocation.args[portIndex + 1]);
    const state = await checkoutState().catch(() => ({ running: false }));
    if (action === 'start' && !state.running && Number.isInteger(port) && !await portFree(port)) {
      console.error(messages.portBusy(port)); process.exitCode = 1; return;
    }
    const child = run(invocation.args, invocation.env);
    if (!hasFlag(flags, '--json')) void announceWhenReady(child);
    return;
  }
  run(invocation.args, invocation.env);
}

if (process.argv[1] && import.meta.url === pathToFileURL(path.resolve(process.argv[1])).href) {
  await main(process.argv[2], process.argv.slice(3));
}
