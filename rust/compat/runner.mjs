import { spawn } from 'node:child_process';
import { mkdtemp, mkdir, writeFile, readdir, readFile, lstat, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { createHash } from 'node:crypto';
import { isDeepStrictEqual } from 'node:util';
import { plan } from './reference.mjs';

async function fingerprint(root) {
  const result = {};
  async function walk(path, relative = '') {
    for (const name of (await readdir(path)).sort()) {
      const full = join(path, name), key = join(relative, name), stat = await lstat(full);
      if (stat.isSymbolicLink()) throw new Error(`Unexpected symlink: ${key}`);
      result[key] = [stat.isDirectory() ? 'directory' : 'file', stat.mode];
      if (stat.isDirectory()) await walk(full, key);
      else result[key].push(createHash('sha256').update(await readFile(full)).digest('hex'));
    }
  }
  await walk(root); return result;
}
export async function compareCandidate(command, request, { timeoutMs = 5000, maxBytes = 1024 * 1024 } = {}) {
  const root = await mkdtemp(join(tmpdir(), 'lasso-compat-'));
  try {
    await mkdir(join(root, 'fixture'));
    await writeFile(join(root, 'fixture', 'snapshot.json'), JSON.stringify(request));
    const before = await fingerprint(root), started = performance.now();
    const result = await new Promise((resolveResult, reject) => {
      const child = spawn(command[0], command.slice(1), { cwd: root, stdio: ['pipe', 'pipe', 'pipe'], detached: process.platform !== 'win32', env: { PATH: process.env.PATH, HOME: root, TMPDIR: root, TEMP: root, TMP: root } });
      const stdout = [], stderr = []; let bytes = 0, failure;
      const stop = (message) => { failure ??= message; try { if (process.platform !== 'win32') process.kill(-child.pid, 'SIGKILL'); else child.kill('SIGKILL'); } catch {} };
      const timer = setTimeout(() => stop('Candidate timeout'), timeoutMs);
      for (const [stream, field] of [[child.stdout, 'stdout'], [child.stderr, 'stderr']]) stream.on('data', chunk => {
        bytes += chunk.length;
        if (bytes > maxBytes) { stop('Candidate output limit'); return; }
        if (field === 'stdout') stdout.push(chunk); else stderr.push(chunk);
      });
      child.on('error', error => { clearTimeout(timer); reject(error); });
      child.stdin.on('error', () => {});
      child.on('close', (code, signal) => { clearTimeout(timer); resolveResult({ stdout: Buffer.concat(stdout).toString('utf8'), stderr: Buffer.concat(stderr).toString('utf8'), code, signal, failure }); });
      child.stdin.end(JSON.stringify(request));
    });
    const elapsedMs = performance.now() - started;
    if (!isDeepStrictEqual(before, await fingerprint(root))) throw new Error('Candidate modified isolated fixture filesystem');
    if (result.failure) throw new Error(result.failure);
    if (result.code !== 0) throw new Error(`Candidate failed (${result.code ?? result.signal}): ${result.stderr.slice(0, 500)}`);
    let actual; try { actual = JSON.parse(result.stdout); } catch { throw new Error('Candidate emitted invalid JSON'); }
    const oracleStart = performance.now(), expected = plan(request), oracleMs = performance.now() - oracleStart;
    if (!isDeepStrictEqual(actual, expected)) throw new Error(`Compatibility mismatch\nexpected=${JSON.stringify(expected)}\nactual=${JSON.stringify(actual)}`);
    return { serviceCount: request.services.length, elapsedMs, oracleMs };
  } finally { await rm(root, { recursive: true, force: true }); }
}
if (process.argv[1] && import.meta.url === new URL(process.argv[1], 'file:').href) {
  const separator = process.argv.indexOf('--');
  if (separator < 0 || process.argv.length <= separator + 1) throw new Error('Usage: node rust/compat/runner.mjs [fixture.json ...] -- /absolute/candidate plan');
  const files = process.argv.slice(2, separator);
  const fixtureFiles = files.length ? files : (await readdir(new URL('./fixtures/', import.meta.url))).filter(name => name.endsWith('.json')).sort().map(name => new URL(`./fixtures/${name}`, import.meta.url));
  for (const file of fixtureFiles) console.log(JSON.stringify({ fixture: String(file), ...await compareCandidate(process.argv.slice(separator + 1), JSON.parse(await readFile(file, 'utf8'))) }));
}
