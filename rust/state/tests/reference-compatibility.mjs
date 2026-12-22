// SPEC-2202 R1: identical disposable documents through actual TS and native readers.
import assert from 'node:assert/strict';
import { mkdtemp, mkdir, readFile, rm, writeFile, chmod } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { readProcessOwnershipRegistry } from '../../../dist/runtime/process/registry.js';
import { readRuntimeGenerationRegistry, readRuntimeInstanceState } from '../../../dist/runtime/instance/registry.js';
import { readStartupTransactionJournal } from '../../../dist/runtime/startup/transaction.js';
import { readRuntimeEndpointAllocationPlan } from '../../../dist/runtime/ports/allocation.js';

const binary = path.resolve(process.argv[2]);
const now = '2026-12-23T00:00:00.000Z';
for (const version of [1, 2]) {
  const root = await mkdtemp(path.join(tmpdir(), 'lasso-native-reference-'));
  try {
    await chmod(root, 0o700);
    await mkdir(path.join(root, '.service-lasso'), { mode: 0o700 });
    await mkdir(path.join(root, 'runtime'), { mode: 0o700 });
    const identity = { workspaceId: 'slw_' + createHash('sha256').update(root).digest('hex').slice(0, 16), canonicalWorkspaceRoot: root };
    const envelope = (kind, payload) => version === 2 ? { schemaVersion: `service-lasso.${kind}.v2`, version, ...identity, ...payload } : { version, ...payload };
    const instance = { instanceId: 'native-reference', generationId: 'native-reference', workspaceRoot: root, servicesRoot: path.join(root, 'custom-services'), runtimeRoot: path.join(root, 'custom-runtime'), apiUrl: 'http://127.0.0.1:17883', apiPort: 17883, pid: process.pid, startedAt: now, updatedAt: now };
    const documents = [
      ['.service-lasso/processes.json', envelope('process-ownership', { updatedAt: now, entries: [] })],
      ['.service-lasso/runtime-generations.json', envelope('runtime-generation', { updatedAt: now, activeGenerationId: null, generations: [] })],
      ['.service-lasso/runtime-instance.json', version === 2 ? envelope('runtime-instance', { instance }) : instance],
      ['.service-lasso/startup-transaction.json', envelope('startup-transaction', { transactionId: 'transaction', generationId: 'generation', instanceId: 'instance', servicesRoot: instance.servicesRoot, workspaceRoot: root, status: 'committed', phase: 'generation_committed', startedAt: now, updatedAt: now, completedActions: [], pendingCompensations: [], startedServiceIds: [], materializationDigests: {} })],
      ['runtime/endpoint-allocation.json', envelope('endpoint-allocation', { allocationId: 'allocation', laneId: 'lane', servicesRoot: instance.servicesRoot, workspaceRoot: root, phase: 'released', endpoints: [] })],
    ].map(([file, value]) => [file, JSON.stringify(value)]);
    for (const [file, bytes] of documents) await writeFile(path.join(root, file), bytes, { mode: 0o600 });
    assert.deepEqual((await readProcessOwnershipRegistry(root)).entries, []);
    assert.deepEqual((await readRuntimeGenerationRegistry(root)).generations, []);
    assert.equal((await readRuntimeInstanceState({ workspaceRoot: root })).instanceId, instance.instanceId);
    assert.equal((await readStartupTransactionJournal(root)).phase, 'generation_committed');
    assert.equal((await readRuntimeEndpointAllocationPlan(root)).allocationId, 'allocation');
    const native = spawnSync(binary, [root, 'inspect'], { encoding: 'utf8', timeout: 10_000 });
    assert.equal(native.status, 0, native.stderr);
    assert.deepEqual(JSON.parse(native.stdout), Array(5).fill(version === 2 ? 'Current' : 'Legacy'));
    for (const [file, bytes] of documents) assert.equal(await readFile(path.join(root, file), 'utf8'), bytes);
    console.log(`PASS reference/native v${version}: five actual readers, custom roots, originals unchanged`);
  } finally { await rm(root, { recursive: true, force: true }); }
}
