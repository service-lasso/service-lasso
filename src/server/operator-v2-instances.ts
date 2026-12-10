import { isIP } from "node:net";
import type { RuntimeInstanceRecord } from "../contracts/api.js";
import { readRuntimeInstanceRegistry } from "../runtime/instance/registry.js";
import { projectionSource } from "./operator-v2-projections.js";

function loopbackOrigin(record: RuntimeInstanceRecord): string | null {
  if (!URL.canParse(record.apiUrl)) return null;
  const url = new URL(record.apiUrl);
  const loopback =
    url.hostname === "localhost" ||
    url.hostname === "[::1]" ||
    (isIP(url.hostname) === 4 && url.hostname.startsWith("127."));
  if (!loopback || !["http:", "https:"].includes(url.protocol) || url.username || url.password) return null;
  const port = Number(url.port || (url.protocol === "https:" ? 443 : 80));
  return port === record.apiPort ? url.origin : null;
}

export function projectLocalInstances(records: RuntimeInstanceRecord[]) {
  const byId = new Map<string, RuntimeInstanceRecord[]>();
  for (const record of records) {
    if (!/^sl_[a-f0-9]{16}$/.test(record.instanceId)) continue;
    const siblings = byId.get(record.instanceId) ?? [];
    siblings.push(record);
    byId.set(record.instanceId, siblings);
  }

  return [...byId.keys()].sort().map((id) => {
    const generations = byId.get(id)!;
    const active = generations.filter((record) => record.status === "active");
    const candidates = active.length ? active : generations;
    const selected = candidates.reduce((latest, current) =>
      current.startedAt > latest.startedAt ? current : latest,
    );
    // A stable instance ID identifies a workspace. Multiple active generations
    // provide no safe, unambiguous endpoint for that workspace.
    const ambiguous = active.length > 1;
    const lastSeen = Date.parse(selected.heartbeatAt);
    return {
      id,
      name: `Service Lasso (${id})`,
      baseUrl: ambiguous ? null : loopbackOrigin(selected),
      status: ambiguous ? ("unknown" as const) : selected.status,
      lastSeen: Number.isFinite(lastSeen) ? new Date(lastSeen).toISOString() : null,
    };
  });
}

export async function listOperatorV2Instances() {
  const registry = await projectionSource(readRuntimeInstanceRegistry());
  return projectLocalInstances(registry.instances);
}
