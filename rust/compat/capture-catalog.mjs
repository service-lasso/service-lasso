// Explicit projection only: never copy runtime commands, environment, source URLs or workspace data.
import { readdir, readFile, writeFile } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';
const root = new URL('../../services/', import.meta.url);
const fields = ['id', 'name', 'enabled', 'depend_on', 'provides', 'requires', 'serviceorder'];
const services = [];
for (const name of (await readdir(root)).sort()) {
  let source;
  try { source = JSON.parse(await readFile(new URL(`${name}/service.json`, root), 'utf8')); }
  catch (error) { if (error.code === 'ENOENT') continue; throw error; }
  const manifest = Object.fromEntries(fields.filter(key => source[key] !== undefined).map(key => [key, source[key]]));
  if (source.execconfig?.serviceorder !== undefined) manifest.execconfig = { serviceorder: source.execconfig.serviceorder };
  if (source.artifact?.platforms) manifest.artifact = { platforms: Object.fromEntries(Object.entries(source.artifact.platforms).map(([key, definition]) => [key, definition === null ? null : Object.fromEntries(['assetName', 'archiveType'].filter(field => definition[field] !== undefined).map(field => [field, definition[field]]))])) };
  services.push(manifest);
}
await writeFile(new URL('./fixtures/catalog.json', import.meta.url), JSON.stringify({ schemaVersion: 'service-lasso-rust-snapshot.v1', services, platform: 'linux', arch: 'x64' }, null, 2) + '\n');
console.log(`Captured ${services.length} allowlisted catalog manifests in ${fileURLToPath(new URL('./fixtures/catalog.json', import.meta.url))}`);
