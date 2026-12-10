import path from 'node:path';
import { lstat, realpath, readFile, writeFile } from 'node:fs/promises';

const ids = ['echo-service', '@node'];
const refusal = () => new Error('Demo smoke input overlay is invalid.');
function validate(manifest, input, serviceId) {
  if (!input || typeof input !== 'object' || Array.isArray(input) || Object.keys(input).some(key => !['ports', 'artifacts'].includes(key))) throw refusal();
  const result = {};
  if (input.ports !== undefined) {
    if (serviceId !== 'echo-service' || !input.ports || typeof input.ports !== 'object' || Array.isArray(input.ports)) throw refusal();
    if (Object.keys(input.ports).some(key => !['service', 'health', 'tcp_health'].includes(key))) throw refusal();
    if (Object.values(input.ports).some(port => !Number.isInteger(port) || port < 1 || port > 65535)) throw refusal();
    result.ports = { ...input.ports };
  }
  if (input.artifacts !== undefined) {
    if (!input.artifacts || typeof input.artifacts !== 'object' || Array.isArray(input.artifacts)) throw refusal();
    result.artifacts = {};
    for (const [platform, pin] of Object.entries(input.artifacts)) {
      const expected = Object.hasOwn(manifest.artifact?.platforms ?? {}, platform) ? manifest.artifact.platforms[platform] : null;
      const source = manifest.artifact?.source;
      if (!expected || !source || !pin || typeof pin !== 'object' || Array.isArray(pin) || Object.keys(pin).some(key => !['assetUrl', 'sha256'].includes(key))) throw refusal();
      if (pin.assetUrl !== `https://github.com/${source.repo}/releases/download/${source.tag}/${expected.assetName}` || !/^[a-f0-9]{64}$/.test(pin.sha256 ?? '')) throw refusal();
      result.artifacts[platform] = { assetUrl: pin.assetUrl, sha256: pin.sha256 };
    }
  }
  return result;
}
async function directManifest(servicesRoot, serviceId) {
  const root = path.resolve(servicesRoot);
  const stat = await lstat(root);
  if (!stat.isDirectory() || stat.isSymbolicLink()) throw refusal();
  const canonical = await realpath(root);
  const child = path.join(canonical, serviceId);
  const childStat = await lstat(child);
  if (!childStat.isDirectory() || childStat.isSymbolicLink() || await realpath(child) !== child) throw refusal();
  const filename = path.join(child, 'service.json');
  const fileStat = await lstat(filename);
  if (!fileStat.isFile() || fileStat.isSymbolicLink()) throw refusal();
  return { filename, manifest: JSON.parse(await readFile(filename, 'utf8')) };
}

/** Capture only ports and immutable verified-artifact coordinates; never file declarations. */
export async function captureDemoSmokeInputs(servicesRoot, expectedManifests) {
  const services = {};
  for (const id of ids) {
    let manifest;
    try { ({ manifest } = await directManifest(servicesRoot, id)); }
    catch (error) { if (error?.code === "ENOENT") continue; throw error; }
    const expected = expectedManifests[id];
    if (manifest.id !== id || manifest.artifact?.source?.repo !== expected.artifact?.source?.repo || manifest.artifact?.source?.tag !== expected.artifact?.source?.tag) throw refusal();
    const input = { ...(id === 'echo-service' ? { ports: manifest.ports } : {}), artifacts: {} };
    for (const [platform, definition] of Object.entries(manifest.artifact?.platforms ?? {})) {
      if (definition.assetUrl !== undefined || definition.sha256 !== undefined) input.artifacts[platform] = { assetUrl: definition.assetUrl, sha256: definition.sha256 };
    }
    services[id] = validate(expected, input, id);
  }
  return services;
}

/** Revalidate the closed overlay after committed reseeding and normal runtime cleanup. */
export async function applyDemoSmokeInputs(servicesRoot, inputs) {
  if (!inputs || typeof inputs !== 'object' || Array.isArray(inputs) || Object.keys(inputs).some(id => !ids.includes(id))) throw refusal();
  const admitted = [];
  for (const [id, input] of Object.entries(inputs)) {
    const { filename, manifest } = await directManifest(servicesRoot, id);
    admitted.push({ filename, manifest, input: validate(manifest, input, id) });
  }
  for (const { filename, manifest, input } of admitted) {
    if (input.ports) manifest.ports = { ...manifest.ports, ...input.ports };
    for (const [platform, pin] of Object.entries(input.artifacts ?? {})) Object.assign(manifest.artifact.platforms[platform], pin);
    await writeFile(filename, `${JSON.stringify(manifest, null, 2)}\n`);
  }
}
