import { spawn } from 'node:child_process';
import { mkdir, mkdtemp, rm } from 'node:fs/promises';
import path from 'node:path';

export const tuiRepository = 'https://github.com/service-lasso/service-lasso-tui.git';

// No shell, credentials, release launcher or privileged local-session exchange.
export function execute(command, args, options = {}) {
  return new Promise((resolve, reject) => {
    const child = spawn(command, args, { ...options, stdio: options.capture ? ['ignore', 'pipe', 'inherit'] : 'inherit' });
    let output = '';
    child.stdout?.setEncoding('utf8').on('data', chunk => { output += chunk; });
    const interrupt = () => child.kill('SIGINT');
    const terminate = () => child.kill('SIGTERM');
    process.on('SIGINT', interrupt);
    process.on('SIGTERM', terminate);
    child.on('error', error => reject(new Error(`Unable to run ${command}: ${error.code || 'spawn failed'}. Check Git and the selected toolchain (stable Rust with Cargo, or Go for npm run tui:go).`)));
    child.on('close', (code, signal) => {
      process.removeListener('SIGINT', interrupt);
      process.removeListener('SIGTERM', terminate);
      if (code !== 0) {
        const error = new Error(`${command} failed (${signal || code}). Check Git/network and build prerequisites; no packaged TUI fallback was used.`);
        error.exitCode = code ?? 1;
        reject(error);
      }
      else resolve(output.trim());
    });
  });
}

export function tuiArguments(flags, environment, api) {
  const has = name => flags.some(flag => [name, name.replace(/^--/, '-')].some(form => flag === form || flag.startsWith(`${form}=`)));
  const args = [...flags];
  if (!has('--api') && !has('--profile') && !has('--connections')
      && !environment.SERVICE_LASSO_API_URL && !environment.SERVICE_LASSO_API_PROFILE
      && !environment.SERVICE_LASSO_CONNECTIONS_CONFIG) args.push('--api', api);
  const tokenName = environment.SERVICE_LASSO_API_TOKEN_ENV || 'SERVICE_LASSO_API_TOKEN';
  if (!has('--profile') && !has('--connections') && !environment.SERVICE_LASSO_API_PROFILE && !environment.SERVICE_LASSO_CONNECTIONS_CONFIG && !has('--connect') && !has('--version') && !has('--help') && !has('-h')
      && !has('--token-env') && !environment[tokenName]) args.push('--connect');
  return args;
}

function rustArguments(flags, environment, api) {
  if (flags.includes('--demo') || flags.includes('--help') || flags.includes('-h')
      || flags.includes('--api') || environment.SERVICE_LASSO_API_URL) return [...flags];
  return [...flags, '--api', api];
}

export async function launchSourceTui({ client = 'rust', root, api, flags, environment = process.env, invoke = execute, report = console.error, prepareEnvironment }) {
  if (client === 'rust' && (environment.SERVICE_LASSO_API_PROFILE || environment.SERVICE_LASSO_CONNECTIONS_CONFIG
      || flags.some(arg => /^--?(profile|connections)(=|$)/.test(arg)))) {
    throw new Error('Profiles and connection files require npm run tui:go.');
  }
  const cache = path.join(root, '.operator-tools', 'live-tui');
  await mkdir(cache, { recursive: true });
  const invocation = await mkdtemp(path.join(cache, 'run-'));
  try {
  let gitOptions = { capture: true };
  const local = environment.SERVICE_LASSO_TUI_SOURCE;
  const source = local ? path.resolve(root, local) : path.join(invocation, 'source');
  if (local) {
    const top = await invoke('git', ['-C', source, 'rev-parse', '--show-toplevel'], { capture: true });
    if (path.resolve(top) !== source) throw new Error('SERVICE_LASSO_TUI_SOURCE must name the root of a local Git checkout.');
  } else {
    await mkdir(source, { recursive: true });
    const gitEnvironment = { ...environment, GIT_CONFIG_NOSYSTEM: '1', GIT_CONFIG_GLOBAL: process.platform === 'win32' ? 'NUL' : '/dev/null', GIT_CONFIG_COUNT: '0' };
    for (const key of Object.keys(gitEnvironment)) if (/^GIT_(DIR|WORK_TREE|COMMON_DIR|CONFIG|CONFIG_PARAMETERS|OBJECT_DIRECTORY|ALTERNATE_OBJECT_DIRECTORIES)$/.test(key)) delete gitEnvironment[key];
    await invoke('git', ['init', '--template=', '--quiet', source], { env: gitEnvironment });
    // Pass the official URL directly: never trust a mutable cached remote URL.
    await invoke('git', ['-C', source, 'fetch', '--no-tags', '--depth=1', tuiRepository, 'refs/heads/develop'], { env: gitEnvironment });
    gitOptions = { env: gitEnvironment, capture: true };
    await invoke('git', ['-C', source, 'checkout', '--detach', '--force', 'FETCH_HEAD'], { env: gitEnvironment });
  }
  const commit = await invoke('git', ['-C', source, 'rev-parse', 'HEAD'], gitOptions);
  if (!/^[0-9a-f]{40}$/.test(commit)) throw new Error('TUI source commit could not be resolved.');
  report(`TUI development source: ${source} @ ${commit}${local ? ' (local checkout; edits included)' : ' (official develop fetched now)'}`);
  const suffix = process.platform === 'win32' ? '.exe' : '';
  let binary;
  if (client === 'go') {
    binary = path.join(invocation, 'service-lasso-tui' + suffix);
    const go = environment.SERVICE_LASSO_TUI_GO || 'go';
    if (environment.SERVICE_LASSO_TUI_GO && !path.isAbsolute(go)) throw new Error('SERVICE_LASSO_TUI_GO must be an absolute executable path.');
    await invoke(go, ['build', '-mod=readonly', '-o', binary, './cmd/service-lasso-tui'], { cwd: source, env: { ...environment, GOWORK: 'off', GOFLAGS: '' } });
  } else {
    // Cargo serializes concurrent builds. Never share artifacts with editable sources.
    const target = local ? path.join(invocation, 'target') : path.join(cache, 'rust', commit);
    const name = 'service-lasso-tui-rs';
    const output = await invoke('cargo', ['build', '--locked', '--release', '--bin', name,
      '--message-format=json-render-diagnostics', '--target-dir', target],
      { cwd: path.join(source, 'rust'), env: environment, capture: true });
    // Cargo configuration may insert a target triple. Never guess a cached executable.
    const artifacts = output.split(/\r?\n/).filter(Boolean).map(line => JSON.parse(line))
      .filter(item => item.reason === 'compiler-artifact' && item.target?.name === name
        && item.target.kind?.includes('bin') && item.executable);
    binary = artifacts[0]?.executable;
    if (artifacts.length !== 1 || !binary.startsWith(target + path.sep)
        || path.normalize(binary) !== binary || path.basename(binary) !== name + suffix) {
      throw new Error('Cargo did not report a unique Rust TUI executable inside the build directory.');
    }
  }
  const launchEnvironment = !local && prepareEnvironment ? await prepareEnvironment(flags, environment) : environment;
  const argumentsFor = client === 'go' ? tuiArguments : rustArguments;
  return await invoke(binary, argumentsFor(flags, launchEnvironment, api), { cwd: root, env: launchEnvironment });
  } finally { await rm(invocation, { recursive: true, force: true }); }
}
