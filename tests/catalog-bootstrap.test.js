import test from 'node:test';
import assert from 'node:assert/strict';
import { copyFile, mkdir, mkdtemp, readFile, rm, symlink, writeFile } from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import { bootstrapInstalledCatalog } from '../dist/runtime/catalog-bootstrap.js';

async function fixture(t) {
  const root = await mkdtemp(path.join(os.tmpdir(), 'lasso-npm-catalog-'));
  t.after(() => rm(root, { recursive: true, force: true }));
  await mkdir(path.join(root, 'dist/runtime'), { recursive: true });
  await copyFile(new URL('../dist/runtime/catalog-bootstrap.js', import.meta.url), path.join(root, 'dist/runtime/catalog-bootstrap.js'));
  await writeFile(path.join(root, 'package.json'), JSON.stringify({ name: '@service-lasso/service-lasso', version: '1.2.3', type: 'module' }));
  await writeFile(path.join(root, 'publish-artifact.json'), JSON.stringify({ packageName: '@service-lasso/service-lasso', version: '1.2.3', artifactKind: 'bounded-npm-publish-payload', operatorCatalog: 'services' }));
  for (const id of ['@cli', '@tui']) {
    await mkdir(path.join(root, 'services', id), { recursive: true });
    await writeFile(path.join(root, 'services', id, 'service.json'), JSON.stringify({ id, version: 'pinned' }));
  }
  const { bootstrapInstalledCatalog: bootstrap } = await import(pathToFileURL(path.join(root, 'dist/runtime/catalog-bootstrap.js')));
  return { root, bootstrap, target: path.join(root, 'consumer-services') };
}

test('AC-2177-2 source/SDK runtime never seeds an absent services root', async t => {
  const { target } = await fixture(t);
  assert.equal(await bootstrapInstalledCatalog(target), false);
  await assert.rejects(readFile(path.join(target, '@cli', 'service.json')), { code: 'ENOENT' });
});

test('AC-2177-2 ordinary installed scaffold seeds absent metadata and preserves existing definitions/state', async t => {
  const { bootstrap, target } = await fixture(t);
  await mkdir(path.join(target, '@cli'), { recursive: true });
  await writeFile(path.join(target, '@cli/service.json'), 'consumer definition');
  await writeFile(path.join(target, '@cli/state.json'), 'consumer installed state');
  assert.equal(await bootstrap(target), true);
  assert.equal(await readFile(path.join(target, '@cli/service.json'), 'utf8'), 'consumer definition');
  assert.equal(await readFile(path.join(target, '@cli/state.json'), 'utf8'), 'consumer installed state');
  const original = await readFile(path.join(target, '@tui/service.json'), 'utf8');
  await bootstrap(target);
  assert.equal(await readFile(path.join(target, '@tui/service.json'), 'utf8'), original);
});

test('AC-2177-2 altered scaffold cannot opt in; linked destination directories are rejected', async t => {
  const { root, bootstrap, target } = await fixture(t);
  await writeFile(path.join(root, 'publish-artifact.json'), JSON.stringify({ packageName: '@service-lasso/service-lasso', version: 'wrong', artifactKind: 'bounded-npm-publish-payload', operatorCatalog: 'services' }));
  assert.equal(await bootstrap(target), false);
  await writeFile(path.join(root, 'publish-artifact.json'), JSON.stringify({ packageName: '@service-lasso/service-lasso', version: '1.2.3', artifactKind: 'bounded-npm-publish-payload', operatorCatalog: 'services' }));
  const outside = path.join(root, 'outside');
  await mkdir(outside);
  await symlink(outside, target, process.platform === 'win32' ? 'junction' : 'dir');
  await assert.rejects(bootstrap(target), /real directory/);
  await assert.rejects(readFile(path.join(outside, '@cli/service.json')), { code: 'ENOENT' });
  await rm(target);
  await mkdir(target);
  await symlink(outside, path.join(target, '@cli'), process.platform === 'win32' ? 'junction' : 'dir');
  await assert.rejects(bootstrap(target), /real directory/);
  await assert.rejects(readFile(path.join(outside, 'service.json')), { code: 'ENOENT' });
});
