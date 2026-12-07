import { createHash } from "node:crypto";
import { ApiError } from "./errors.js";
import { buildOperatorV2Operation, type OperatorV2Availability, type OperatorV2Capability } from "./operator-v2.js";
import type { McpGuardedActionFacade, McpGuardedActionResponse } from "../runtime/operator/mcp-guarded-actions.js";
import type { McpOperationPublicRecord } from "../runtime/operator/mcp-operations.js";
import type { McpHttpAuthorization } from "../runtime/operator/mcp-auth.js";
import type { ServiceRecoveryHistoryState } from "../runtime/recovery/history.js";

export const operatorV2RuntimeActions = ["runtime_start_all", "runtime_stop_all"] as const;
export type OperatorV2RuntimeAction = typeof operatorV2RuntimeActions[number];

export function isOperatorV2RuntimeAction(action: string): action is OperatorV2RuntimeAction {
  return (operatorV2RuntimeActions as readonly string[]).includes(action);
}

export function operatorV2FleetRevision(value: unknown): string {
  return `runtime-${createHash("sha256").update(JSON.stringify(value)).digest("hex")}`;
}

export function operatorV2FleetBody(value: unknown, execute: boolean): Record<string, string> {
  if (!value || typeof value !== "object" || Array.isArray(value)) throw new ApiError("invalid_request", 400, "A runtime action object is required.");
  const body = value as Record<string, unknown>;
  const keys = execute
    ? ["actionId", "planId", "expectedRevision", "idempotencyKey", "confirmationId", "confirmationResponse"]
    : ["actionId", "expectedRevision"];
  if (Object.keys(body).length !== keys.length || keys.some(key => typeof body[key] !== "string" || !(body[key] as string).length || (body[key] as string).length > 200) ||
      Object.keys(body).some(key => !keys.includes(key)) || !isOperatorV2RuntimeAction(body.actionId as string)) {
    throw new ApiError("invalid_request", 400, "The runtime action fields are invalid.");
  }
  return body as Record<string, string>;
}

export function operatorV2GuardedAvailability(plan: { executable: boolean; skippedReason: string | null }): OperatorV2Availability {
  return { supported: true, available: plan.executable, reasonCode: plan.executable ? null : plan.skippedReason === "no_runtime_targets_require_mutation" ? "no_mutation_required" : "dependency_blocked" };
}

export function operatorV2FleetCapability(actionId: OperatorV2RuntimeAction, availability: OperatorV2Availability): OperatorV2Capability {
  return { id: actionId, availability, requiredProfile: "administrator", requiredScopes: ["service-lasso:read", "service-lasso:runtime:admin"],
    confirmationPolicy: "required", bindingRequirements: ["graph_revision", "definition_revision", "runtime_generation", "model_epoch", "allocation_revision", "artifact_revision"] };
}

export function operatorV2FleetPreview(preview: McpGuardedActionResponse, expectedRevision: string, generation: string) {
  return { scope: "runtime" as const, actionId: preview.action, planId: preview.preflight.planId, expectedRevision,
    generation, modelEpoch: generation, targets: [...preview.preflight.targets],
    effects: [preview.action === "runtime_start_all" ? "start_runtime" : "stop_runtime"],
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
    return { kind: event.kind, at: event.at, status: event.kind === "monitor" ? "observed" : event.ok ? "succeeded" : "failed",
      phase: event.kind === "hook" ? (event.phase === "preStart" || event.phase === "postStart" || event.phase === "preStop" || event.phase === "postStop" ? event.phase : "hook") : null,
      stepCount: hasSteps ? Math.min(event.steps.length, 100) : 0,
      failedSteps: hasSteps ? Math.min(event.steps.filter(step => !step.ok).length, 100) : 0,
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
