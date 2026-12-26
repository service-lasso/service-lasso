// Linux and Windows. Test the actual reference lock and process inspector.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { createInterface } from 'node:readline';
import { lstat, readFile, rmdir, utimes, writeFile } from 'node:fs/promises';
import { basename, dirname, join, resolve } from 'node:path';
import { getWorkspaceLifecycleLockPath, withWorkspaceLifecycleLock } from '../../../dist/runtime/process/registry.js';
import { inspectProcess, classifyProcessIdentity } from '../../../dist/runtime/process/identity.js';

assert.ok(['linux', 'win32'].includes(process.platform));
const windows = process.platform === 'win32';
const peer = spawn(resolve(process.argv[2]), [], {
  env: windows ? { PATH: '', TEMP: process.env.TEMP, TMP: process.env.TMP, SystemRoot: process.env.SystemRoot } : { PATH: '' }, stdio: ['pipe', 'pipe', 'inherit'],
});
const closed = once(peer, 'close');
const lines = createInterface({ input: peer.stdout })[Symbol.asyncIterator]();
async function bounded(promise) {
  let timer;
  try {
    return await Promise.race([promise, new Promise((_, reject) => {
      timer = setTimeout(() => reject(new Error('owner deadline')), windows ? 30000 : 10000);
    })]);
  } finally { clearTimeout(timer); }
}
async function next() {
  const { value, done } = await bounded(lines.next());
  assert.ok(!done);
  return value;
}
async function send(command, expected = 'ok') {
  peer.stdin.write(command);
  assert.equal(await next(), expected);
}
let work;
let clean = false;
try {
  work = await next();
  if (windows) {
    assert.match(basename(work), /^lasso-handover-[a-f0-9]{32}$/);
    assert.equal(resolve(dirname(work)).toLowerCase(), resolve(process.env.TEMP).toLowerCase());
  } else {
    assert.match(work, /^\/tmp\/lasso-handover-[a-zA-Z0-9_-]+$/);
  }
  const state = join(work, '.service-lasso');
  for (const dir of [work, state]) {
    const stat = await lstat(dir);
    assert.ok(stat.isDirectory() && !stat.isSymbolicLink());
    if (!windows) assert.ok(stat.uid === process.getuid() && !(stat.mode & 0o077));
  }
  const lock = getWorkspaceLifecycleLockPath(work);
  await withWorkspaceLifecycleLock(work, async () => {
    const before = await readFile(lock);
    await send('a', 'refused');
    assert.deepEqual(await readFile(lock), before);
  });
  await send('a');
  const owner = JSON.parse(await readFile(lock, 'utf8'));
  assert.equal(owner.pid, peer.pid);
  assert.equal(classifyProcessIdentity(owner.identity, await inspectProcess(peer.pid)), 'owned');
  // An invalid fingerprint would allow the stale-lock cleanup to take it.
  await utimes(lock, new Date(0), new Date(0));
  await assert.rejects(withWorkspaceLifecycleLock(work, async () => {
    throw new Error('concurrent writer admitted');
  }), /Timed out waiting for workspace lifecycle lock/);
  await send('c');
  const held = await readFile(lock);
  await writeFile(lock, 'changed owner record');
  await send('c', 'refused');
  await send('r', 'refused');
  assert.equal(await readFile(lock, 'utf8'), 'changed owner record');
  await writeFile(lock, held);
  await send('r');
  await withWorkspaceLifecycleLock(work, async () => {
    assert.equal(JSON.parse(await readFile(lock, 'utf8')).pid, process.pid);
  });
  await send('a');
  assert.ok(peer.kill('SIGKILL'));
  const result = await bounded(closed);
  if (windows) assert.ok(result[0] !== 0 || result[1] === 'SIGKILL');
  else assert.deepEqual(result, [null, 'SIGKILL']);
  await withWorkspaceLifecycleLock(work, async () => {
    assert.equal(JSON.parse(await readFile(lock, 'utf8')).pid, process.pid);
  });
  await rmdir(state);
  await rmdir(work);
  clean = true;
  console.log(`PASS ${process.platform} native and reference exclusion, aged identity, changed record, release and owner-death recovery`);
} finally {
  if (!clean) {
    if (peer.exitCode === null && peer.signalCode === null) peer.kill('SIGKILL');
    await bounded(closed);
    console.error('Retained failed rehearsal', work);
  }
}
