import { isIP } from 'node:net';
import { launchSourceTui } from './source-tui.mjs';
import { spawn } from 'node:child_process';
import { createWriteStream, existsSync, mkdirSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const repositoryRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const builtCli = path.join(repositoryRoot, 'dist', 'cli.js');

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
    // Provide the preferred port but let Core's default "preferred" policy pick
    // another free port when it is busy. An explicit --port-policy in flags is
    // appended below and takes precedence.
    args.push('--port', environment.SERVICE_LASSO_PORT || '17883');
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
  setup: (adminUrl) => adminUrl
    ? `Almost there: finish the one-time setup in your browser at ${adminUrl}, then run this again.`
    : 'Almost there: finish the one-time setup in Service Admin, then run this again.',
  banner: (url, needsSetup, flagged, adminUrl) => [
    '',
    `  Service Lasso is running at ${url}`,
    ...(needsSetup
      ? [adminUrl
        ? `  First time? Finish the one-time setup in your browser: ${adminUrl}`
        : '  First time? Finish the one-time setup in Service Admin.']
      : []),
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
  const [config, registry, setup, auth, allocation] = await Promise.all([
    load('runtime/config.js'), load('runtime/instance/registry.js'),
    load('runtime/setup/first-run.js'), load('runtime/auth/local-auth-store.js'),
    load('runtime/ports/allocation.js'),
  ]);
  return { config, registry, setup, auth, allocation };
}

function formatBrowserHost(host) {
  if (typeof host !== 'string' || host.length === 0) return undefined;
  const alreadyBracketed = host.startsWith('[') && host.endsWith(']');
  return host.includes(':') && !alreadyBracketed ? `[${host}]` : host;
}

// Service Admin is served over HTTP even when Core records the "ui" endpoint with
// a transport protocol like tcp. Build the browser URL from the host and port
// Core actually allocated, falling back to parsing the recorded URL.
export function serviceAdminUrlFromPlan(plan) {
  const endpoint = plan?.endpoints?.find(entry =>
    entry?.ownerType === 'service' && entry?.ownerId === '@serviceadmin'
    && (entry?.selectors?.host !== undefined || entry?.selectors?.port !== undefined
      || typeof entry?.selectors?.url === 'string'));
  if (!endpoint) return undefined;
  const { host, port, url } = endpoint.selectors ?? {};
  let resolvedHost = host;
  let resolvedPort = port;
  if ((resolvedHost === undefined || resolvedPort === undefined) && typeof url === 'string') {
    try {
      const parsed = new URL(url);
      if (resolvedHost === undefined) resolvedHost = parsed.hostname;
      if (resolvedPort === undefined) resolvedPort = parsed.port;
    } catch {
      // Ignore an unparseable recorded URL; the caller falls back to URL-free copy.
    }
  }
  const browserHost = formatBrowserHost(resolvedHost);
  if (browserHost === undefined || resolvedPort === undefined || resolvedPort === '') return undefined;
  return `http://${browserHost}:${resolvedPort}/`;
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
  let adminUrl;
  try {
    adminUrl = serviceAdminUrlFromPlan(await core.allocation.readRuntimeEndpointAllocationPlan(config.workspaceRoot));
  } catch {
    // Fall back to a URL-free message when the resolved plan is unreadable.
  }
  return { running: true, url: lane.endpoint, ready, adminUrl };
}

function hasFlag(flags, name) { return flags.some(flag => flag === name || flag.startsWith(name + '=')); }

// The wrapper owns --verbose; Core does not accept it. --json and --verbose both
// keep the raw inherited output so machine output and full diagnostics stay intact.
export function wrapperFlags(flags) {
  return {
    verbose: hasFlag(flags, '--verbose'),
    json: hasFlag(flags, '--json'),
    core: flags.filter(flag => flag !== '--verbose' && !flag.startsWith('--verbose=')),
  };
}

export function extractBlockers(output) {
  const blockers = [];
  for (const line of output.split(/\r?\n/)) {
    const match = /^\s*-\s*blocker:\s*(.+)$/.exec(line);
    if (!match) continue;
    const text = match[1].trim();
    if (text && !blockers.includes(text)) blockers.push(text);
  }
  return blockers;
}

export function resolveLogPath(environment = process.env) {
  const workspaceRoot = environment.SERVICE_LASSO_WORKSPACE_ROOT || path.join(repositoryRoot, 'workspace');
  return path.join(workspaceRoot, 'logs', 'npm-start.log');
}

// One plain-English failure line for the quiet path. Explicit blockers are
// reported directly; everything else points at the log file. Port allocation is
// Core's responsibility, so a busy preferred port is not a wrapper failure.
// No credentials are read or printed.
export function startFailureMessage({ output = '', logPath }) {
  const blockers = extractBlockers(output);
  if (blockers.length > 0) return `Service Lasso could not start: ${blockers.join('; ')}`;
  return `Service Lasso could not start. Details are in ${logPath}.`;
}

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

// Quiet start/restart: pipe the child's output into <workspaceRoot>/logs/npm-start.log
// instead of the terminal. The log keeps the raw child output (including stack
// traces); the terminal only shows the ready banner and, on failure, one plain line.
function runQuiet(args, env, { logPath, announce }) {
  mkdirSync(path.dirname(logPath), { recursive: true });
  const log = createWriteStream(logPath, { flags: 'a' });
  const child = spawn(process.execPath, ['--enable-source-maps', ...args], {
    cwd: repositoryRoot, env, stdio: ['inherit', 'pipe', 'pipe'],
  });
  let captured = '';
  let interrupted = false;
  const attach = (stream) => {
    stream.setEncoding('utf8');
    stream.on('data', (chunk) => {
      log.write(chunk);
      captured = (captured + chunk).slice(-256 * 1024);
    });
  };
  if (child.stdout) attach(child.stdout);
  if (child.stderr) attach(child.stderr);
  // Also support stop signals sent to the wrapper alone, outside a terminal group.
  const forward = (signal) => { interrupted = true; if (child.exitCode === null) child.kill(signal); };
  const interrupt = () => forward('SIGINT');
  const terminate = () => forward('SIGTERM');
  process.on('SIGINT', interrupt);
  process.on('SIGTERM', terminate);
  child.on('error', (error) => { console.error(error.message); process.exitCode = 1; });
  child.on('exit', () => {
    process.removeListener('SIGINT', interrupt);
    process.removeListener('SIGTERM', terminate);
  });
  child.on('close', async (code, signal) => {
    log.end();
    process.exitCode = code ?? (signal ? 1 : 0);
    const intentional = interrupted || signal === 'SIGINT' || signal === 'SIGTERM';
    if (intentional) return;
    if (process.exitCode !== 0) {
      console.error(startFailureMessage({ output: captured, logPath }));
      return;
    }
    // The child can exit 0 on its own when this checkout's Core is already
    // running (already_running); still show the banner so the user knows.
    await announce();
  });
  return child;
}

// Returns an announcer that prints the short next-steps banner at most once,
// whether it is triggered by the readiness poll or by the child exiting.
function createBannerAnnouncer() {
  let printed = false;
  return async () => {
    if (printed) return false;
    const state = await checkoutState().catch(() => ({ running: false }));
    if (!state.running) return false;
    printed = true;
    console.log(messages.banner(state.url, !state.ready, false, state.adminUrl));
    return true;
  };
}

// Prints the short next-steps banner once this checkout's Core is reachable.
async function announceWhenReady(child, announce) {
  const deadline = Date.now() + 30 * 60_000;
  while (child.exitCode === null && Date.now() < deadline) {
    await new Promise(resolve => setTimeout(resolve, 1000).unref());
    const state = await checkoutState().catch(() => ({ running: false }));
    if (state.running && child.exitCode === null) {
      await new Promise(resolve => setTimeout(resolve, 1500).unref());
      if (child.exitCode === null) await announce();
      return;
    }
  }
}

async function main(action, flags) {
  if (!nodeSupported()) { console.error(messages.node(process.version)); process.exitCode = 1; return; }
  if (action === 'check') return;
  const isTui = action === 'tui' || action === 'tui:go';
  if (isTui || action === 'cli') {
    const state = await checkoutState().catch(() => ({ running: false }));
    if (!state.running) { console.error(messages.notRunning); process.exitCode = 1; return; }
    if (!state.ready) { console.error(messages.setup(state.adminUrl)); process.exitCode = 1; return; }
    if (isTui) {
      try { await launchSourceTui({ client: action === 'tui:go' ? 'go' : 'rust', root: repositoryRoot, api: state.url, flags, prepareEnvironment: async (args, env) => {
        const effective = { ...env };
        const core = await loadCore();
        const config = core.config.resolveRuntimeConfig();
        const discover = () => core.registry.discoverRuntimeLane(config);
        const target = await discover();
        const origin = new URL(target.endpoint || 'http://invalid');
        const explicit = args.some(arg => /^--?(api|profile|connections|connect|setup|demo|help|h|version|V|token-env)(=|$)/.test(arg))
          || env.SERVICE_LASSO_API_URL || env.SERVICE_LASSO_API_PROFILE || env.SERVICE_LASSO_CONNECTIONS_CONFIG;
        if (explicit) return effective;
        if (target.classification !== 'selected' || !target.selectedGenerationId || origin.protocol !== 'http:'
            || !(['localhost', '[::1]'].includes(origin.hostname) || (isIP(origin.hostname) === 4 && origin.hostname.startsWith('127.'))) || origin.username || origin.password
            || origin.pathname !== '/' || origin.search || origin.hash) throw new Error('Cannot verify the running loopback Core.');
        effective.SERVICE_LASSO_API_URL = origin.origin;
        if (process.platform === 'linux' && !env.SERVICE_LASSO_API_TOKEN && !env.SERVICE_LASSO_API_TOKEN_ENV) {
          const auth = await import(pathToFileURL(path.join(repositoryRoot, 'dist/runtime/auth/local-tui-session.js')).href);
          const token = await auth.requestLocalTuiSession({ workspaceRoot: path.resolve(config.workspaceRoot),
            servicesRoot: path.resolve(config.servicesRoot), generationId: target.selectedGenerationId, origin: origin.origin }).catch(() => null);
          const current = await discover();
          if (current.classification !== 'selected' || current.selectedGenerationId !== target.selectedGenerationId
              || current.endpoint !== target.endpoint) throw new Error('The owning Core generation changed before source TUI launch.');
          if (token) effective.SERVICE_LASSO_API_TOKEN = token;
        }
        return effective;
      } }); }
      catch (error) { console.error(error.message); process.exitCode = error.exitCode ?? 1; }
      return;
    }
    // CLI retains the packaged launcher: the pinned, checksum-verified client
    // attaches to the running Core through Core's local session.
    run([builtCli, action, ...flags], process.env);
    return;
  }
  const { verbose, json, core } = wrapperFlags(flags);
  const invocation = stackInvocation(action, core);
  if (action === 'start' || action === 'restart') {
    // Default is quiet; --verbose and --json keep today's raw inherited output.
    const announce = createBannerAnnouncer();
    const child = verbose || json
      ? run(invocation.args, invocation.env)
      : runQuiet(invocation.args, invocation.env, { logPath: resolveLogPath(invocation.env), announce });
    if (!json) void announceWhenReady(child, announce);
    return;
  }
  run(invocation.args, invocation.env);
}

if (process.argv[1] && import.meta.url === pathToFileURL(path.resolve(process.argv[1])).href) {
  await main(process.argv[2], process.argv.slice(3));
}
