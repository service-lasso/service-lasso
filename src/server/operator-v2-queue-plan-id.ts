import { createHash } from "node:crypto";
import type { McpGuardedActionName } from "../runtime/operator/mcp-guarded-actions.js";
import type { OperatorActionItem, OperatorActionSourceKind } from "../runtime/operator/action-queue.js";

/**
 * Queue row plan handles (#2133). A plan applies only to open, service-scoped
 * rows whose source kind has a closed remediation mapping. Kept dependency-free
 * so the queue projection and the plan handlers derive the same handle.
 */
export const QUEUE_PLAN_REMEDIATIONS: Readonly<Partial<Record<OperatorActionSourceKind, McpGuardedActionName>>> = Object.freeze({
  update: "update_check",
  config_drift: "service_configure",
  blocked_start: "service_start",
  failed_check: "service_restart",
  recovery: "service_restart",
});

function digest(value: unknown): string {
  return createHash("sha256").update(JSON.stringify(value)).digest("hex");
}

export function queueRowRemediation(item: Pick<OperatorActionItem, "status" | "source">): McpGuardedActionName | null {
  if (item.status !== "open" || !item.source.serviceId || item.source.serviceId === "@runtime") return null;
  if (!/^@?[A-Za-z0-9][A-Za-z0-9._-]{0,127}$/u.test(item.source.serviceId)) return null;
  return QUEUE_PLAN_REMEDIATIONS[item.source.kind] ?? null;
}

/** Deterministic public plan handle for a queue row, or null when no plan applies. */
export function queueRowPlanId(item: OperatorActionItem): string | null {
  const remediation = queueRowRemediation(item);
  if (!remediation) return null;
  return `queue-plan-${remediation.replaceAll("_", "-")}-${digest({ id: item.id, dedupeKey: item.dedupeKey, kind: item.source.kind,
    serviceId: item.source.serviceId, updatedAt: item.updatedAt, remediation }).slice(0, 32)}`;
}

