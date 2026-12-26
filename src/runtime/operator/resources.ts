import { randomUUID } from "node:crypto";
import { readFile } from "node:fs/promises";
import { cpus, freemem, totalmem } from "node:os";
import { execFile } from "node:child_process";
import { promisify } from "node:util";
import type { DiscoveredService } from "../../contracts/service.js";
import { managedRootCounters } from "../execution/supervisor.js";

const epoch = randomUUID();
let ticks: Promise<number | null> | undefined;

function ticksPerSecond() {
  return ticks ??= promisify(execFile)("/usr/bin/getconf", ["CLK_TCK"], { timeout: 1000, maxBuffer: 256 })
    .then(({ stdout }) => Number(stdout.trim()))
    .then(n => Number.isSafeInteger(n) && n > 0 ? n : null, () => null);
}

async function devices(path: string, network: boolean) {
  if (process.platform !== "linux") return null;
  const text = await readFile(path, "utf8").catch(() => null);
  if (!text) return null;
  const result = [];
  for (const line of text.trim().split("\n").slice(network ? 2 : 0)) {
    const parts = line.trim().split(/\s+/);
    const name = network ? parts[0].replace(/:$/, "") : parts[2];
    if (!name || !/^[a-zA-Z0-9_.-]{1,64}$/.test(name)) return null;
    if (network ? name === "lo" : /^(loop|ram)\d+$/.test(name)) continue;
    const read = Number(parts[network ? 1 : 5]) * (network ? 1 : 512);
    const write = Number(parts[9]) * (network ? 1 : 512);
    if (![read, write].every(n => Number.isSafeInteger(n) && n >= 0)) return null;
    result.push({ name, read, write });
    if (result.length > 128) return null;
  }
  return result.length ? result : null;
}

export async function resourceSamples(services: DiscoveredService[]) {
  const hz = process.platform === "linux" && services.length ? await ticksPerSecond() : null;
  const [network, disks, rows] = await Promise.all([
    devices("/proc/net/dev", true), devices("/proc/diskstats", false),
    Promise.all(services.map(async service => ({
      serviceId: service.manifest.id,
      root: hz ? await managedRootCounters(service, hz) : null,
    }))),
  ]);
  const times = cpus().map(c => c.times);
  const busyMs = times.reduce((sum, t) => sum + t.user + t.nice + t.sys + t.irq, 0);
  const totalMs = times.reduce((sum, t) => sum + t.idle, busyMs);
  return { epoch, observedAt: new Date().toISOString(), monotonicMs: Math.floor(performance.now()),
    cpu: times.length ? { busyMs, totalMs, cores: times.length } : null,
    totalBytes: totalmem(), freeBytes: freemem(), network, disks, rows };
}
