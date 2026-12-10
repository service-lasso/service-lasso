import test from 'node:test';
import assert from 'node:assert/strict';
import { mkdtemp, mkdir, readFile, readdir, realpath, rm, stat, symlink, writeFile } from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import { detachServiceForRemoval, inspectServiceRemoval } from '../dist/runtime/operator/service-removal.js';
import { getProcessRegistryPath, recordProcessOwnership, transitionProcessOwnership, readStrictProcessOwnershipCustody } from '../dist/runtime/process/registry.js';
import { resetLifecycleState } from '../dist/runtime/lifecycle/store.js';

function context(id = 'removal-unit', role) {
  const serviceRoot = path.join('/nonexistent-removal-proof/services', id);
  return { servicesRoot: '/nonexistent-removal-proof/services', workspaceRoot: '/nonexistent-removal-proof/workspace',
    generation: 'removal-unit-generation', allocationId: null, definitionRevision: 'definition-unit', dependents: [],
    service: { serviceRoot, manifestPath: path.join(serviceRoot, 'service.json'), manifest: { id, ...(role ? { role } : {}) } } };
}

test('#1543 protected namespace and provider, and registered dependents, block before filesystem custody', async () => {
  resetLifecycleState();
  for (const input of [context('@internal-service'), context('ordinary-provider', 'provider')]) {
    assert.deepEqual(await inspectServiceRemoval(input), { revision: null, reasonCode: 'service_protected' });
  }
  assert.deepEqual(await inspectServiceRemoval({ ...context(), dependents: ['dependent'] }), { revision: null, reasonCode: 'service_has_dependents' });
  assert.deepEqual(await inspectServiceRemoval(context()), {
    revision: null, reasonCode: process.platform === 'win32' ? 'platform_unsupported' : 'source_unavailable',
  });
});

test('#1543 a stopped service beneath symlinked services and workspace roots can be inspected and removed', { skip: process.platform === 'win32' }, async () => {
  resetLifecycleState();
  const realRoot = await mkdtemp(path.join(os.tmpdir(), 'removal-symlink-real-'));
  const linkParent = await mkdtemp(path.join(os.tmpdir(), 'removal-symlink-link-'));
  const linkedRoot = path.join(linkParent, 'root');
  await symlink(realRoot, linkedRoot);
  const input = context(); input.servicesRoot = path.join(linkedRoot, 'services'); input.workspaceRoot = path.join(linkedRoot, 'workspace');
  input.service.serviceRoot = path.join(input.servicesRoot, 'removal-unit'); input.service.manifestPath = path.join(input.service.serviceRoot, 'service.json');
  await mkdir(input.service.serviceRoot, { recursive: true }); await mkdir(input.workspaceRoot);
  await writeFile(input.service.manifestPath, JSON.stringify(input.service.manifest));
  try {
    assert.notEqual(await realpath(linkedRoot), linkedRoot, 'fixture root is reached through a symlink');
    await recordProcessOwnership(input.workspaceRoot, { ownerType: 'service', ownerId: 'removal-unit', serviceId: 'removal-unit',
      generationId: input.generation, runtimeInstanceId: 'removal-unit-runtime', pid: process.pid, ownerRoot: input.service.serviceRoot,
      lifecycleState: 'running', source: 'runtime' });
    await transitionProcessOwnership(input.workspaceRoot, 'service', 'removal-unit', 'stopped', 'not_running');
    const inspect = () => inspectServiceRemoval(input);
    const allowed = await inspect();
    assert.equal(allowed.reasonCode, null);
    assert.match(allowed.revision, /^service-removal-/);
    await detachServiceForRemoval({ workspaceRoot: input.workspaceRoot, servicesRoot: input.servicesRoot,
      serviceId: 'removal-unit', expectedRevision: allowed.revision, inspect });
    await assert.rejects(stat(input.service.serviceRoot), { code: 'ENOENT' });
    const retained = path.join(input.servicesRoot, '.service-lasso-removed');
    const entries = await readdir(retained); assert.equal(entries.length, 1);
    const manifest = JSON.parse(await readFile(path.join(retained, entries[0], 'service', 'service.json'), 'utf8'));
    assert.equal(manifest.id, 'removal-unit');
  } finally {
    resetLifecycleState();
    await rm(linkParent, { recursive: true, force: true });
    await rm(realRoot, { recursive: true, force: true });
  }
});

test('#1543 malformed ownership custody cannot normalize into removal permission or recover from a backup', { skip: process.platform === 'win32' }, async () => {
  resetLifecycleState();
  const root = await mkdtemp(path.join(os.tmpdir(), 'removal-strict-custody-'));
  const input = context(); input.servicesRoot = path.join(root, 'services'); input.workspaceRoot = path.join(root, 'workspace');
  input.service.serviceRoot = path.join(input.servicesRoot, 'removal-unit'); input.service.manifestPath = path.join(input.service.serviceRoot, 'service.json');
  await mkdir(input.service.serviceRoot, { recursive: true }); await mkdir(input.workspaceRoot);
  await writeFile(input.service.manifestPath, JSON.stringify(input.service.manifest));
  try {
    assert.equal((await inspectServiceRemoval(input)).reasonCode, 'source_unavailable', 'missing custody is not empty safe custody');
    await recordProcessOwnership(input.workspaceRoot, { ownerType: 'service', ownerId: 'removal-unit', serviceId: 'removal-unit',
      generationId: input.generation, runtimeInstanceId: 'removal-unit-runtime', pid: process.pid, ownerRoot: input.service.serviceRoot,
      lifecycleState: 'running', source: 'runtime' });
    await transitionProcessOwnership(input.workspaceRoot, 'service', 'removal-unit', 'stopped', 'not_running');
    const registryPath = getProcessRegistryPath(input.workspaceRoot);
    const valid = JSON.parse(await readFile(registryPath, 'utf8'));
    const allowed = await inspectServiceRemoval(input); assert.equal(allowed.reasonCode, null); assert.match(allowed.revision, /^service-removal-/);
    const cases = [
      { ...valid, entries: [...valid.entries, null] },
      { ...valid, entries: [...valid.entries, valid.entries[0]] },
      { ...valid, entries: [{ ...valid.entries[0], pid: -1 }] },
      { ...valid, entries: [{ ...valid.entries[0], identity: { malformed: true } }] },
      { ...valid, entries: [{ ...valid.entries[0], lifecycleState: 'running' }] },
      { ...valid, entries: [{ ...valid.entries[0], identityStatus: 'owned' }] },
    ];
    for (const document of cases) {
      await writeFile(registryPath, JSON.stringify(document));
      assert.equal((await readStrictProcessOwnershipCustody(input.workspaceRoot)).registry, null, JSON.stringify(document.entries));
      assert.deepEqual(await inspectServiceRemoval(input), { revision: null, reasonCode: 'source_unavailable' });
    }
    await writeFile(registryPath, '{corrupt');
    assert.equal((await readStrictProcessOwnershipCustody(input.workspaceRoot)).registry, null, 'a valid crash backup cannot authorize removal');
    assert.equal((await inspectServiceRemoval(input)).reasonCode, 'source_unavailable');
    assert.equal(JSON.parse(await readFile(input.service.manifestPath, 'utf8')).id, 'removal-unit');
  } finally { resetLifecycleState(); await rm(root, { recursive: true, force: true }); }
});
