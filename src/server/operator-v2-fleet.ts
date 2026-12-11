import { createHash } from "node:crypto";
import { ApiError } from "./errors.js";
import { buildOperatorV2Operation, type OperatorV2Availability, type OperatorV2Capability } from "./operator-v2.js";
import type { McpGuardedActionFacade, McpGuardedActionResponse } from "../runtime/operator/mcp-guarded-actions.js";
import type { McpOperationPublicRecord } from "../runtime/operator/mcp-operations.js";
import type { McpHttpAuthorization } from "../runtime/operator/mcp-auth.js";
import type { ServiceRecoveryHistoryState } from "../runtime/recovery/history.js";

export const operatorV2DefaultRuntimeActions = ["runtime_start_all", "runtime_stop_all"] as const;
export const operatorV2ExtendedRuntimeActions = ["runtime_reload", "runtime_set_autostart"] as const;
export const operatorV2RuntimeActions = [...operatorV2DefaultRuntimeActions, ...operatorV2ExtendedRuntimeActions] as const;
export type OperatorV2DefaultRuntimeAction = typeof operatorV2DefaultRuntimeActions[number];
export type OperatorV2ExtendedRuntimeAction = typeof operatorV2ExtendedRuntimeActions[number];
export type OperatorV2RuntimeAction = typeof operatorV2RuntimeActions[number];

export interface OperatorV2RuntimeBody extends Record<string, unknown> {
  actionId: OperatorV2RuntimeAction;
  expectedRevision: string;
  planId?: string;
  idempotencyKey?: string;
  confirmationId?: string;
  confirmationResponse?: string;
  autostart?: boolean;
}

export function isOperatorV2RuntimeAction(action: string): action is OperatorV2RuntimeAction {
  return (operatorV2RuntimeActions as readonly string[]).includes(action);
}

export function operatorV2RuntimeActionPermission(action: OperatorV2RuntimeAction): "service:start" | "service:stop" | "service:reload" | "service:configure" {
  if (action === "runtime_start_all") return "service:start";
  if (action === "runtime_stop_all") return "service:stop";
  if (action === "runtime_reload") return "service:reload";
  return "service:configure";
}

const operatorV2RuntimeCapabilityAuthority: Record<OperatorV2RuntimeAction, { profile: OperatorV2Capability["requiredProfile"]; scope: string }> = {
  runtime_start_all: { profile: "administrator", scope: "service-lasso:runtime:admin" },
  runtime_stop_all: { profile: "administrator", scope: "service-lasso:runtime:admin" },
  runtime_reload: { profile: "operator", scope: "service-lasso:lifecycle:write" },
  runtime_set_autostart: { profile: "maintainer", scope: "service-lasso:config:write" },
};

export function operatorV2FleetRevision(value: unknown): string {
  return `runtime-${createHash("sha256").update(JSON.stringify(value)).digest("hex")}`;
}

export function operatorV2FleetBody(value: unknown, execute: boolean): OperatorV2RuntimeBody {
  if (!value || typeof value !== "object" || Array.isArray(value)) throw new ApiError("invalid_request", 400, "A runtime action object is required.");
  const body = value as Record<string, unknown>;
  if (!isOperatorV2RuntimeAction(body.actionId as string)) throw new ApiError("invalid_request", 400, "The runtime action fields are invalid.");
  const actionId = body.actionId as OperatorV2RuntimeAction;
  const keys = execute
    ? ["actionId", "planId", "expectedRevision", "idempotencyKey", "confirmationId", "confirmationResponse"]
    : actionId === "runtime_set_autostart"
      ? ["actionId", "expectedRevision", "autostart"]
      : ["actionId", "expectedRevision"];
  const stringKeys = keys.filter(key => key !== "autostart");
  if (Object.keys(body).length !== keys.length || keys.some(key => !Object.hasOwn(body, key)) ||
      Object.keys(body).some(key => !keys.includes(key)) ||
      stringKeys.some(key => typeof body[key] !== "string" || !(body[key] as string).length || (body[key] as string).length > 200) ||
      (!execute && actionId === "runtime_set_autostart" && typeof body.autostart !== "boolean")) {
    throw new ApiError("invalid_request", 400, "The runtime action fields are invalid.");
  }
  return body as unknown as OperatorV2RuntimeBody;
}

export function operatorV2GuardedAvailability(plan: { executable: boolean; skippedReason: string | null }): OperatorV2Availability {
  return { supported: true, available: plan.executable, reasonCode: plan.executable ? null : plan.skippedReason === "no_runtime_targets_require_mutation" ? "no_mutation_required" : "dependency_blocked" };
}

export function operatorV2FleetCapability(actionId: OperatorV2RuntimeAction, availability: OperatorV2Availability): OperatorV2Capability {
  const authority = operatorV2RuntimeCapabilityAuthority[actionId];
  return { id: actionId, availability, requiredProfile: authority.profile, requiredScopes: ["service-lasso:read", authority.scope],
    confirmationPolicy: "required", bindingRequirements: ["graph_revision", "definition_revision", "runtime_generation", "model_epoch", "allocation_revision", "artifact_revision"] };
}

export function operatorV2FleetPreview(preview: McpGuardedActionResponse, expectedRevision: string, generation: string, autostart?: boolean) {
  const effects = preview.action === "runtime_reload"
    ? ["reload_runtime"]
    : preview.action === "runtime_set_autostart"
      ? [autostart === true ? "enable_autostart" : "disable_autostart"]
      : [preview.action === "runtime_start_all" ? "start_runtime" : "stop_runtime"];
  return { scope: "runtime" as const, actionId: preview.action, planId: preview.preflight.planId, expectedRevision,
    generation, modelEpoch: generation, targets: [...preview.preflight.targets],
    effects,
    availability: operatorV2GuardedAvailability(preview.preflight),
    confirmation: { required: preview.confirmation.required, id: preview.confirmation.id,
      phraseKey: preview.confirmation.confirmationPhrase ?? null, expiresAt: preview.confirmation.expiresAt },
    expiresAt: preview.confirmation.expiresAt ?? new Date(Date.now() + 60_000).toISOString() };
}

/** The underlying facade retains ownership of the actual execution plan. The
 * additional v2 context binds the entire fleet to its current generation. */
export function bindOperatorV2FleetFacade(facade: McpGuardedActionFacade, revision: () => Promise<string>): McpGuardedActionFacade {
  return {
    preflight: async (action, parameters) => ({ ...await facade.preflight(action, parameters), contextRevision: await revision() }),
    execute: async (action, parameters, approved, options) => {
      const current = await facade.preflight(action, parameters);
      if (JSON.stringify({ ...current, contextRevision: await revision() }) !== JSON.stringify(approved)) throw new ApiError("binding_stale", 409, "The runtime context changed before execution.");
      return await facade.execute(action, parameters, current, options);
    },
    snapshot: facade.snapshot?.bind(facade),
  };
}

export function buildOperatorV2FleetOperation(input: McpOperationPublicRecord) {
  if (!isOperatorV2RuntimeAction(input.action)) return buildOperatorV2Operation(input);
  return { scope: "runtime" as const, operationId: input.operationId, actionId: input.action,
    targets: [...input.targetIds], status: input.status, phase: input.phase, outcome: input.outcome,
    correlationId: input.correlationId, createdAt: input.createdAt, updatedAt: input.updatedAt,
    expiresAt: input.expiresAt, cancellationSupported: input.cancellationSupported };
}

export function projectOperatorV2Recovery(history: ServiceRecoveryHistoryState) {
  return history.events.slice(-100).reverse().map(event => {
    const hasSteps = event.kind === "doctor" || event.kind === "hook";
    return { kind: event.kind, at: new Date(event.at).toISOString(), status: event.kind === "monitor" ? "observed" : event.ok ? "succeeded" : "failed",
      phase: event.kind === "hook" ? (["preRestart", "postRestart", "preUpgrade", "postUpgrade", "rollback", "onFailure"].includes(event.phase) ? event.phase : "hook") : null,
      stepCount: hasSteps ? event.steps.length : 0,
      failedSteps: hasSteps ? event.steps.filter(step => !step.ok).length : 0,
      blocked: hasSteps ? event.blocked : false };
  });
}

export function operatorV2MutationRequestFingerprint(body: Record<string, unknown>, authorization: McpHttpAuthorization, binding: { workspaceRoot: string; servicesRoot: string; serviceId?: string }): string {
  return createHash("sha256").update(JSON.stringify({ binding,
    request: Object.fromEntries(Object.entries(body).sort(([left], [right]) => left.localeCompare(right))),
    actor: { actorId: authorization.actor.actorId, clientId: authorization.actor.clientId,
      permissionProfile: authorization.actor.permissionProfile, scopes: [...authorization.actor.scopes].sort() },
  })).digest("hex");
}
