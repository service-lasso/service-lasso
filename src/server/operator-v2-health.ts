import type { DiscoveredService } from "../contracts/service.js";
import type { ServiceLifecycleState } from "../runtime/lifecycle/types.js";
import { evaluateServiceHealth } from "../runtime/health/evaluateHealth.js";
import { isProviderRole } from "../runtime/roles.js";
import type { OperatorV2Service } from "./operator-v2.js";

/** Current read-only observation, never a cached transition or running-only guess. */
async function observeOperatorV2Health(
  service: DiscoveredService,
  lifecycle: ServiceLifecycleState,
  globalEnv: Record<string, string>,
): Promise<OperatorV2Service["healthStatus"]> {
  const provider = isProviderRole(service.manifest);
  if (!provider && !service.manifest.healthcheck && !service.manifest.healthchecks?.length) return "not_configured";
  if (!lifecycle.running && !(provider && lifecycle.installed && lifecycle.configured)) return "unknown";
  const checks = service.manifest.healthchecks;
  if ((checks?.length ?? 0) > 16) return "unknown";
  const bounded = (check: NonNullable<typeof service.manifest.healthcheck>) => ({ ...check, timeout: Math.min(check.timeout ?? 2_000, 2_000) });
  const manifest = { ...service.manifest,
    ...(service.manifest.healthcheck ? { healthcheck: bounded(service.manifest.healthcheck) } : {}),
    ...(checks ? { healthchecks: checks.map(bounded) } : {}),
  };
  const health = await evaluateServiceHealth(manifest, lifecycle, service.serviceRoot, service, globalEnv);
  return health.type === "unknown" ? "unknown" : health.healthy ? "healthy" : "unhealthy";
}

/** Per API instance: coalesce concurrent reads, cap probe concurrency and refresh at most once/second. */
export class OperatorV2HealthObserver {
  private readonly entries = new Map<string, { binding: string; expiresAt: number; result: Promise<OperatorV2Service["healthStatus"]> }>();
  private active = 0;
  private readonly waiting: Array<() => void> = [];

  async observe(service: DiscoveredService, lifecycle: ServiceLifecycleState, globalEnv: Record<string, string>): Promise<OperatorV2Service["healthStatus"]> {
    const binding = JSON.stringify([service.manifest, lifecycle, globalEnv]);
    const key = service.manifest.id;
    const previous = this.entries.get(key);
    if (previous?.binding === binding && previous.expiresAt > Date.now()) return previous.result;
    // Bound retained metadata independently of service churn.
    if (this.entries.size >= 1024) this.entries.clear();
    const entry = { binding, expiresAt: Number.POSITIVE_INFINITY, result: Promise.resolve("unknown" as OperatorV2Service["healthStatus"]) };
    entry.result = this.run(() => observeOperatorV2Health(service, lifecycle, globalEnv))
      .catch(() => "unknown" as const)
      .finally(() => { entry.expiresAt = Date.now() + 1_000; });
    this.entries.set(key, entry);
    return entry.result;
  }

  private async run<T>(action: () => Promise<T>): Promise<T> {
    if (this.active >= 4) await new Promise<void>(resolve => this.waiting.push(resolve));
    else this.active++;
    try { return await action(); }
    finally {
      const next = this.waiting.shift();
      if (next) next();
      else this.active--;
    }
  }
}
