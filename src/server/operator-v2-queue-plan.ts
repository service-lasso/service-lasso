import { createHash, randomUUID } from "node:crypto";
import { readdir, rm } from "node:fs/promises";
import path from "node:path";
import type { DiscoveredService } from "../contracts/service.js";
import { appendAuditEvent } from "../runtime/audit/store.js";
import type { McpHttpAuthorization } from "../runtime/operator/mcp-auth.js";
import {
  assertMcpGuardedActionAuthorization,
  guardedActionExecutionId,
  invokeMcpGuardedAction,
  preflightMcpGuardedActionExecution,
  readGuardedConfirmationPlan,
  type McpGuardedActionFacade,
  type McpGuardedActionName,
  type McpGuardedActionPlan,
} from "../runtime/operator/mcp-guarded-actions.js";
import type { McpOperationService } from "../runtime/operator/mcp-operations.js";
import { mutateOperatorActionItem, readOperatorActionQueue } from "../runtime/operator/action-queue.js";
import { QUEUE_PLAN_REMEDIATIONS, queueRowRemediation } from "./operator-v2-queue-plan-id.js";
import { readPrivateJson, writePrivateJson } from "../runtime/security/private-json.js";
import { buildServiceMutationDefinitionRevision } from "../runtime/setup/definition-revision.js";
import { buildOperatorV2Operation, buildOperatorV2Preview, operatorV2Effects } from "./operator-v2.js";
import { operatorV2MutationRequestFingerprint } from "./operator-v2-fleet.js";
import { projectionRevision, projectionSource, projectQueue } from "./operator-v2-projections.js";
import { boundReviewPage, parseReviewBinding, requireReviewBody, requireReviewRowId, sameReviewIdentity, type ReviewBindingIdentity } from "./operator-v2-reviews.js";
import { ApiError } from "./errors.js";

/**
 * operator/v2 queue plan execution (#2133).
 *
 * An open, service-scoped queue row whose source kind has a closed remediation
 * mapping publishes a deterministic `planId`. The plan is the remediation
 * runtime action for that kind; executing it runs the action through the
 * runtime's own guarded facade and, on success, acknowledges the row.
 *
 * Preview is CAS-bound to the projection page the client read (exactly like
 * the #2128 acknowledge/defer writes) and issues a guarded
 * `queue_plan_execute` plan with a typed `confirm queue-plan-execute <hex>`
 * phrase: the remediation starts, restarts, configures or checks a service,
 * so it is never applied without that phrase. The actor must also hold the
 * remediation action's own guarded profile and scope. Execute re-proves the
 * page revision from current state, re-preflights the remediation, refuses
 * any drift, and audits `operator.action.plan_execute`.
 */

export const QUEUE_PLAN_ACTION = "queue_plan_execute" as const;
const QUEUE_PLAN_EFFECT = "acknowledge_queue";
const QUEUE_PLAN_PREVIEW_TTL_MS = 300_000;
const QUEUE_PLAN_PREVIEW_ID_PATTERN = /^queue-plan-[a-f0-9-]{36}$/u;
const QUEUE_ROUTE = "/api/operator/v2/queue";

/** operator/v2 action id (and effect map key) for each remediation. */
const REMEDIATION_V2_ACTION: Readonly<Record<string, string>> = Object.freeze({
  update_check: "update_check",
  service_configure: "service_configure",
  service_start: "service_start",
  service_restart: "service_restart",
});

function digest(value: unknown): string {
  return createHash("sha256").update(JSON.stringify(value)).digest("hex");
}

export function queuePlanEffects(remediation: McpGuardedActionName): string[] {
  return [...new Set([...operatorV2Effects(REMEDIATION_V2_ACTION[remediation] ?? remediation, []), QUEUE_PLAN_EFFECT])];
}

interface StoredQueuePlanPreview {
  version: 1;
  context: string;
  serviceId: string;
  rowId: string;
  rowPlanId: string;
  remediation: McpGuardedActionName;
  expectedRevision: string;
  binding: string;
  definitionRevision: string;
  remediationRevision: string;
  expiresAt: string;
}

function planContext(input: { workspaceRoot: string; servicesRoot: string; serviceRoot: string }): string {
  return digest({ kind: "queue-plan", workspaceRoot: path.resolve(input.workspaceRoot), servicesRoot: path.resolve(input.servicesRoot), serviceRoot: path.resolve(input.serviceRoot) });
}

function previewDirectory(workspaceRoot: string): string {
  return path.join(workspaceRoot, ".service-lasso", "operator-v2", "queue-plan");
}

function previewPath(workspaceRoot: string, previewId: string): string {
  if (!QUEUE_PLAN_PREVIEW_ID_PATTERN.test(previewId)) throw new ApiError("binding_stale", 409, "The queue plan preview is unavailable.");
  return path.join(previewDirectory(workspaceRoot), `${previewId}.json`);
}

function isStoredPreview(value: unknown): value is StoredQueuePlanPreview {
  if (!value || typeof value !== "object" || Array.isArray(value)) return false;
  const record = value as Partial<StoredQueuePlanPreview>;
  return record.version === 1 && typeof record.context === "string" && typeof record.serviceId === "string"
    && typeof record.rowId === "string" && typeof record.rowPlanId === "string"
    && typeof record.remediation === "string" && Object.values(QUEUE_PLAN_REMEDIATIONS).includes(record.remediation)
    && typeof record.expectedRevision === "string" && typeof record.binding === "string"
    && typeof record.definitionRevision === "string" && typeof record.remediationRevision === "string"
    && typeof record.expiresAt === "string";
}

async function writePreview(workspaceRoot: string, previewId: string, stored: StoredQueuePlanPreview): Promise<void> {
  const directory = previewDirectory(workspaceRoot);
  const entries = await readdir(directory).catch((error: NodeJS.ErrnoException) => {
    if (error.code === "ENOENT") return [] as string[];
    throw error;
  });
  let active = 0;
  for (const entry of entries) {
    if (!/^queue-plan-[a-f0-9-]{36}\.json$/u.test(entry)) continue;
    const file = path.join(directory, entry);
    const previous = (await readPrivateJson(workspaceRoot, file).catch(() => null)) as StoredQueuePlanPreview | null;
    if (!previous || Date.parse(previous.expiresAt) <= Date.now()) await rm(file, { force: true });
    else active += 1;
  }
  if (active >= 64) throw new ApiError("dependency_blocked", 429, "Queue plan preview capacity reached.");
  await writePrivateJson(workspaceRoot, previewPath(workspaceRoot, previewId), stored);
}

/** Recompute the bound page from current queue state; refuse any change since the client read it. */
async function provePage(workspaceRoot: string, stored: StoredQueuePlanPreview, identity: ReviewBindingIdentity) {
  const binding = parseReviewBinding(stored.binding);
  if (!binding || binding.route !== QUEUE_ROUTE || !sameReviewIdentity(binding, identity)) {
    throw new ApiError("binding_stale", 409, "The queue plan binding changed.");
  }
  const items = (await projectionSource(readOperatorActionQueue(workspaceRoot, { strict: true }))).items;
  const query = new URLSearchParams(binding.query);
  const rows = projectQueue(items, query);
  if (projectionRevision({ rows, binding: stored.binding }) !== stored.expectedRevision) {
    throw new ApiError("revision_conflict", 409, "The queue changed since it was read; refresh and retry.");
  }
  const row = rows.find((candidate) => candidate.rowId === stored.rowId);
  if (!row || row.status !== "open" || row.planId !== stored.rowPlanId || row.serviceId !== stored.serviceId) {
    throw new ApiError("revision_conflict", 409, "The queue row plan changed; refresh and retry.");
  }
}

function bindQueuePlanFacade(input: {
  service: DiscoveredService;
  workspaceRoot: string;
  servicesRoot: string;
  previewId: string;
  stored: StoredQueuePlanPreview;
  identity: ReviewBindingIdentity;
  actor: string;
  runtimeFacade: McpGuardedActionFacade;
}): McpGuardedActionFacade {
  const { service, workspaceRoot, servicesRoot, previewId, stored, identity, actor, runtimeFacade } = input;
  const serviceId = service.manifest.id;
  const effects = queuePlanEffects(stored.remediation);
  const revision = `queue-plan-${digest({ context: stored.context, serviceId, rowId: stored.rowId, rowPlanId: stored.rowPlanId,
    remediation: stored.remediation, expectedRevision: stored.expectedRevision, remediationRevision: stored.remediationRevision })}`;
  const stable = () => QUEUE_PLAN_PREVIEW_ID_PATTERN.test(previewId) && stored.serviceId === serviceId
    && stored.context === planContext({ workspaceRoot, servicesRoot, serviceRoot: service.serviceRoot })
    && Date.parse(stored.expiresAt) > Date.now();
  const remediationPlan = async (): Promise<McpGuardedActionPlan> => {
    const plan = await runtimeFacade.preflight(stored.remediation, { serviceId });
    if (!plan.executable || remediationRevisionOf(plan) !== stored.remediationRevision) {
      throw new ApiError("revision_conflict", 409, "The remediation plan changed; refresh and retry.");
    }
    return plan;
  };
  return {
    preflight: async () => {
      let executable = stable();
      if (executable) {
        try { await provePage(workspaceRoot, stored, identity); await remediationPlan(); } catch { executable = false; }
      }
      return { action: QUEUE_PLAN_ACTION, targets: [serviceId], effects, executable, skippedReason: executable ? null : "revision_conflict", revision, contextRevision: revision };
    },
    execute: async (_action, parameters, approved, options) => {
      if (parameters.serviceId !== previewId || approved.revision !== revision || !stable()) {
        throw new ApiError("binding_stale", 409, "The queue plan preview is stale.");
      }
      await provePage(workspaceRoot, stored, identity);
      const plan = await remediationPlan();
      const auditBase = {
        workspaceRoot,
        serviceRoot: service.serviceRoot,
        source: "operator" as const,
        action: "operator.action.plan_execute",
        actor,
        subject: stored.rowId,
        serviceId,
        method: "POST",
        routeTemplate: "/api/operator/v2/services/:serviceId/execute",
      };
      options?.signal?.throwIfAborted();
      const result = await runtimeFacade.execute(stored.remediation, { serviceId }, plan, options);
      let acknowledged = false;
      if (result.ok && result.status === "succeeded") {
        try {
          await mutateOperatorActionItem(workspaceRoot, stored.rowId, "acknowledge", { actor, reason: `operator/v2 queue plan ${stored.remediation}` });
          acknowledged = true;
        } catch {
          acknowledged = false;
        }
      }
      await appendAuditEvent({
        ...auditBase,
        outcome: result.ok ? "success" : "failure",
        statusCode: 200,
        summary: result.ok
          ? `Queue plan ${stored.remediation} completed through operator/v2${acknowledged ? " and the row was acknowledged" : ""}.`
          : `Queue plan ${stored.remediation} failed safely through operator/v2.`,
        metadata: { remediation: stored.remediation, remediationStatus: result.status, acknowledged },
      });
      return {
        ...result,
        targets: [serviceId],
        effects: acknowledged ? effects : effects.filter((effect) => effect !== QUEUE_PLAN_EFFECT),
        summary: result.ok
          ? acknowledged ? "Queue plan completed and the queue row was acknowledged." : "Queue plan completed; the queue row could not be acknowledged."
          : "Queue plan failed safely; the queue row stays open.",
      };
    },
  };
}

/** Stable binding over the remediation's own plan (its revision, targets and effects). */
function remediationRevisionOf(plan: McpGuardedActionPlan): string {
  return digest({ action: plan.action, targets: plan.targets, effects: plan.effects, revision: plan.revision ?? null, contextRevision: plan.contextRevision ?? null });
}

export interface OperatorV2QueuePlanContext {
  service: DiscoveredService;
  workspaceRoot: string;
  servicesRoot: string;
  authorization: McpHttpAuthorization;
  identity: ReviewBindingIdentity;
  actor: string;
  runtimeFacade: McpGuardedActionFacade;
}

async function assertQueuePlanAuthorization(workspaceRoot: string, authorization: McpHttpAuthorization, remediation: McpGuardedActionName) {
  await assertMcpGuardedActionAuthorization({ workspaceRoot, operatingMode: "guarded", authorization, action: QUEUE_PLAN_ACTION });
  // No escalation: the actor must also be allowed to run the remediation itself.
  await assertMcpGuardedActionAuthorization({ workspaceRoot, operatingMode: "guarded", authorization, action: remediation });
}

/** Resolve the queue row a preview targets (its service decides which service context applies). */
export async function resolveQueuePlanRow(input: { workspaceRoot: string; rawRowId: string; body: unknown; identity: ReviewBindingIdentity }) {
  const rowId = requireReviewRowId(input.rawRowId);
  const body = requireReviewBody(input.body, ["expectedRevision"]);
  const items = (await projectionSource(readOperatorActionQueue(input.workspaceRoot, { strict: true }))).items;
  const bound = boundReviewPage({ expectedRevision: body.expectedRevision as string, route: QUEUE_ROUTE, identity: input.identity, rowId,
    rowsFor: (query) => projectQueue(items, query) });
  const item = items.find((candidate) => candidate.id === rowId);
  const remediation = item ? queueRowRemediation(item) : null;
  if (!item || !remediation || bound.row.planId === null || bound.row.status !== "open") {
    throw new ApiError("unsupported_capability", 422, "No executable plan applies to this queue row.");
  }
  return { rowId, row: bound.row, binding: bound.binding, expectedRevision: body.expectedRevision as string, remediation };
}

export async function handleOperatorV2QueuePlanPreview(input: OperatorV2QueuePlanContext & {
  resolved: Awaited<ReturnType<typeof resolveQueuePlanRow>>;
  generation: string;
  modelEpoch: string;
}) {
  const { service, workspaceRoot, servicesRoot, authorization, identity, actor, runtimeFacade, resolved } = input;
  const serviceId = service.manifest.id;
  if (resolved.row.serviceId !== serviceId) throw new ApiError("not_found", 404, "The requested row is not available.");
  await assertQueuePlanAuthorization(workspaceRoot, authorization, resolved.remediation);
  const remediationPlan = await runtimeFacade.preflight(resolved.remediation, { serviceId });
  if (!remediationPlan.executable) {
    throw new ApiError("dependency_blocked", 409, "The queue row remediation cannot run in the current service state.");
  }
  const definitionRevision = await buildServiceMutationDefinitionRevision(service);
  const previewId = `queue-plan-${randomUUID()}`;
  const stored: StoredQueuePlanPreview = {
    version: 1,
    context: planContext({ workspaceRoot, servicesRoot, serviceRoot: service.serviceRoot }),
    serviceId,
    rowId: resolved.rowId,
    rowPlanId: resolved.row.planId as string,
    remediation: resolved.remediation,
    expectedRevision: resolved.expectedRevision,
    binding: resolved.binding,
    definitionRevision,
    remediationRevision: remediationRevisionOf(remediationPlan),
    expiresAt: new Date(Date.now() + QUEUE_PLAN_PREVIEW_TTL_MS).toISOString(),
  };
  await writePreview(workspaceRoot, previewId, stored);
  const facade = bindQueuePlanFacade({ service, workspaceRoot, servicesRoot, previewId, stored, identity, actor, runtimeFacade });
  const preview = await invokeMcpGuardedAction({ workspaceRoot, operatingMode: "guarded", authorization, facade, action: QUEUE_PLAN_ACTION,
    parameters: { serviceId: previewId, execute: false } });
  if (!preview.preflight.executable || !preview.confirmation.id || !preview.confirmation.confirmationPhrase) {
    throw new ApiError("revision_conflict", 409, "The queue plan is stale.");
  }
  // The confirmation cannot outlive the stored plan it authorizes.
  const confirmationExpiry = preview.confirmation.expiresAt ?? stored.expiresAt;
  const expiresAt = Date.parse(confirmationExpiry) < Date.parse(stored.expiresAt) ? confirmationExpiry : stored.expiresAt;
  return buildOperatorV2Preview({
    serviceId,
    actionId: QUEUE_PLAN_ACTION,
    definitionRevision,
    expectedRevision: resolved.expectedRevision,
    generation: input.generation,
    modelEpoch: input.modelEpoch,
    planId: preview.preflight.planId,
    targets: [serviceId],
    effects: queuePlanEffects(resolved.remediation),
    confirmationId: preview.confirmation.id,
    confirmationPhrase: preview.confirmation.confirmationPhrase,
    confirmationExpiresAt: expiresAt,
    expiresAt,
  });
}

export async function handleOperatorV2QueuePlanExecute(input: OperatorV2QueuePlanContext & {
  operationService: McpOperationService;
  body: { planId: string; idempotencyKey: string; confirmationId: string; confirmationResponse: string; expectedRevision: string };
}) {
  const { service, workspaceRoot, servicesRoot, authorization, identity, actor, runtimeFacade, operationService, body } = input;
  await assertMcpGuardedActionAuthorization({ workspaceRoot, operatingMode: "guarded", authorization, action: QUEUE_PLAN_ACTION });
  const requestFingerprint = operatorV2MutationRequestFingerprint(body, authorization, {
    workspaceRoot: path.resolve(workspaceRoot), servicesRoot: path.resolve(servicesRoot), serviceId: service.manifest.id,
  });
  const existing = await operationService.findGuardedExecutionClaim({
    authorization, action: QUEUE_PLAN_ACTION, requestFingerprint,
    guardedExecutionId: guardedActionExecutionId(authorization.actor.actorId, authorization.actor.clientId, body.idempotencyKey),
  });
  if (existing) return { kind: "accepted" as const, operation: buildOperatorV2Operation(existing.operation) };
  const binding = await readGuardedConfirmationPlan({ workspaceRoot, authorization, action: QUEUE_PLAN_ACTION,
    confirmationId: body.confirmationId, confirmationPhrase: body.confirmationResponse, planId: body.planId });
  const previewId = binding.parameters.serviceId ?? "";
  if (!QUEUE_PLAN_PREVIEW_ID_PATTERN.test(previewId)) throw new ApiError("binding_stale", 409, "The queue plan preview is unavailable.");
  const stored = (await readPrivateJson(workspaceRoot, previewPath(workspaceRoot, previewId))) as unknown;
  if (!isStoredPreview(stored)
    || stored.context !== planContext({ workspaceRoot, servicesRoot, serviceRoot: service.serviceRoot })
    || stored.serviceId !== service.manifest.id
    || stored.expectedRevision !== body.expectedRevision
    || Date.parse(stored.expiresAt) <= Date.now()) {
    throw new ApiError("binding_stale", 409, "The queue plan preview is stale.");
  }
  await assertQueuePlanAuthorization(workspaceRoot, authorization, stored.remediation);
  await provePage(workspaceRoot, stored, identity);
  if (await buildServiceMutationDefinitionRevision(service) !== stored.definitionRevision) {
    throw new ApiError("revision_conflict", 409, "The service definition revision changed.");
  }
  const facade = bindQueuePlanFacade({ service, workspaceRoot, servicesRoot, previewId, stored, identity, actor, runtimeFacade });
  const parameters = { serviceId: previewId, execute: true as const, idempotencyKey: body.idempotencyKey,
    confirmationId: body.confirmationId, confirmationPhrase: body.confirmationResponse };
  const preflight = await preflightMcpGuardedActionExecution({ workspaceRoot, operatingMode: "guarded", authorization, facade,
    action: QUEUE_PLAN_ACTION, parameters,
    hasDurableClaim: (guardedExecutionId) => operationService.hasGuardedExecutionClaim({ authorization, guardedExecutionId }) });
  const submission = await operationService.submit({
    authorization,
    action: QUEUE_PLAN_ACTION,
    targetIds: [service.manifest.id],
    cancellationSupported: false,
    guardedExecutionId: preflight.guardedExecutionId,
    requestFingerprint,
    alwaysAccept: true,
    deduplicateByGuardedExecution: true,
    execute: (signal, reportProgress, correlationId) => invokeMcpGuardedAction({ workspaceRoot, operatingMode: "guarded", authorization, facade,
      action: QUEUE_PLAN_ACTION, parameters, signal, reportProgress, correlationId }),
  });
  if (submission.kind !== "accepted") throw new ApiError("invalid_request", 400, "Durable queue plan submission was not accepted.");
  return { kind: "accepted" as const, operation: buildOperatorV2Operation(submission.payload.operation) };
}
