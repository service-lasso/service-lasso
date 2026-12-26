import { cpus, platform, arch } from 'node:os';
import { readFile } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';
import { compareCandidate } from './runner.mjs';
const split = process.argv.indexOf('--');
const command = split === -1 ? [process.execPath, fileURLToPath(new URL('./reference.mjs', import.meta.url))] : process.argv.slice(split + 1);
const samples = 10;
const catalog = JSON.parse(await readFile(new URL('./fixtures/catalog.json', import.meta.url), 'utf8'));
const workloads = [['catalog', catalog], ...[10, 100, 1000].map(count => [`chain-${count}`, {
  schemaVersion: 'service-lasso-rust-snapshot.v1',
  services: Array.from({ length: count }, (_, index) => ({ id: `service-${String(index).padStart(4, '0')}`, name: `Synthetic ${index}`, ...(index ? { depend_on: [`service-${String(index - 1).padStart(4, '0')}`] } : {}) })), platform: 'linux', arch: 'x64',
}])];
const percentile = (values, p) => [...values].sort((a,b)=>a-b)[Math.ceil(values.length * p)-1];
const observations = [];
for (const [name, request] of workloads) {
  const results = [];
  for (let index = 0; index < samples; index++) results.push(await compareCandidate(command, request));
  observations.push({ name, services: request.services.length, samples, candidateWallMs: { p50: percentile(results.map(r=>r.elapsedMs), .5), p95: percentile(results.map(r=>r.elapsedMs), .95) }, oracleInProcessMs: { p50: percentile(results.map(r=>r.oracleMs), .5), p95: percentile(results.map(r=>r.oracleMs), .95) } });
}
console.log(JSON.stringify({ host: { platform: platform(), arch: arch(), cpu: cpus()[0]?.model, node: process.version }, methodology: '10 separate process launches per workload; candidate wall time includes spawn/stdin/parse/exit, excludes fixture setup/fingerprint/cleanup; oracle is warm in-process imported TS plan; p95 nearest rank, 10 samples, exploratory only', observations }, null, 2));
