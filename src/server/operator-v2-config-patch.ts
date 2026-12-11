import { createHash, randomUUID } from "node:crypto";
import { readdir, readFile, rm } from "node:fs/promises";
import path from "node:path";
import type { DiscoveredService } from "../contracts/service.js";
import { appendAuditEvent } from "../runtime/audit/store.js";
import { getLifecycleState } from "../runtime/lifecycle/store.js";
import type { McpHttpAuthorization } from "../runtime/operator/mcp-auth.js";
import {
  assertMcpGuardedActionAuthorization,
  guardedActionExecutionId,
  invokeMcpGuardedAction,
  preflightMcpGuardedActionExecution,
  readGuardedConfirmationPlan,
  type McpGuardedActionFacade,
} from "../runtime/operator/mcp-guarded-actions.js";
import type { McpOperationService } from "../runtime/operator/mcp-operations.js";
import { saveServiceConfigDocument } from "../runtime/operator/service-config-editor.js";
import { readPrivateJson, writePrivateJson } from "../runtime/security/private-json.js";
import { buildServiceMutationDefinitionRevision } from "../runtime/setup/definition-revision.js";
import { buildOperatorV2Operation, buildOperatorV2Preview } from "./operator-v2.js";
import { operatorV2ConfigScalarSelectors } from "./operator-v2-forms.js";
import { operatorV2MutationRequestFingerprint } from "./operator-v2-fleet.js";
import { ApiError } from "./errors.js";

/**
 * operator/v2 config apply (#2128).
 *
 * The TUI edits the scalar fields that `config-form` publishes and posts the
 * edit as a bounded operation list to `config-preview`. Core validates every
 * operation against the published selector declarations, computes the draft
 * against the exact current manifest bytes, and issues a guarded
 * `config_patch` plan with a typed confirmation phrase. Nothing is written
 * until `/services/:id/execute` presents that phrase; execute re-derives the
 * draft from the same current bytes, refuses any drift, saves through the same
 * backup-first editor as the v1 PUT route, and audits the save.
 *
 * The draft itself is never stored or echoed: only the operation list (which is
 * limited to non-secret scalar selectors) and content hashes are persisted.
 */

export const CONFIG_PATCH_ACTION = "config_patch" as const;
const CONFIG_PATCH_EFFECT = "materialize_config";
const CONFIG_PATCH_PREVIEW_TTL_MS = 300_000;
const CONFIG_PATCH_PREVIEW_ID_PATTERN = /^config-patch-[a-f0-9-]{36}$/u;
const MAX_OPERATIONS = 128;
const MAX_STRING_BYTES = 4096;
const SELECTOR_KEYS = new Set(Object.keys(operatorV2ConfigScalarSelectors));

export interface ConfigPatchOperation {
  op: "set" | "unset";
  selector: string;
  value?: unknown;
}

interface StoredConfigPatchPreview {
  version: 1;
  context: string;
  serviceId: string;
  operations: ConfigPatchOperation[];
  currentHash: string;
  draftHash: string;
  definitionRevision: string;
  expiresAt: string;
}

function sha256(content: string): string {
  return createHash("sha256").update(content).digest("hex");
}

function digest(value: unknown): string {
  return createHash("sha256").update(JSON.stringify(value)).digest("hex");
}

function invalid(message: string): never {
  throw new ApiError("invalid_request", 400, message);
}

function validateScalar(selector: string, value: unknown): void {
  const declaration = operatorV2ConfigScalarSelectors[selector];
  const constraints = declaration.constraints as { minimum?: number; maximum?: number; values?: string[]; maxBytes?: number };
  switch (declaration.type) {
    case "boolean":
      if (typeof value !== "boolean") invalid("The configuration value does not match the declared field type.");
      return;
    case "integer":
      if (typeof value !== "number" || !Number.isSafeInteger(value)
        || (constraints.minimum !== undefined && value < constraints.minimum)
        || (constraints.maximum !== undefined && value > constraints.maximum)) {
        invalid("The configuration value does not meet the declared integer constraints.");
      }
      return;
    case "enum":
      if (typeof value !== "string" || !(constraints.values ?? []).includes(value)) {
        invalid("The configuration value is not one of the declared choices.");
      }
      return;
    case "string":
      if (typeof value !== "string" || !value.trim()
        || Buffer.byteLength(value, "utf8") > (constraints.maxBytes ?? MAX_STRING_BYTES)
        || /[\p{Cc}\u2028\u2029]/u.test(value)) {
        invalid("The configuration value does not meet the declared string constraints.");
      }
      return;
    default:
      invalid("The configuration selector is not editable.");
  }
}

/** Parse and validate a config-preview body. Exported for contract tests. */
export function parseConfigPatchPreviewBody(value: unknown): { expectedRevision: string; operations: ConfigPatchOperation[] } {
  if (!value || typeof value !== "object" || Array.isArray(value)) invalid("A configuration preview object is required.");
  const body = value as Record<string, unknown>;
  if (Object.keys(body).sort().join(",") !== "expectedRevision,operations") invalid("Invalid configuration preview fields.");
  if (typeof body.expectedRevision !== "string" || !body.expectedRevision || body.expectedRevision.length > 200) {
    invalid("expectedRevision is required.");
  }
  if (!Array.isArray(body.operations) || body.operations.length === 0 || body.operations.length > MAX_OPERATIONS) {
    invalid("Between 1 and 128 configuration operations are required.");
  }
  const seen = new Set<string>();
  const operations = body.operations.map((entry): ConfigPatchOperation => {
    if (!entry || typeof entry !== "object" || Array.isArray(entry)) invalid("Each configuration operation must be an object.");
    const operation = entry as Record<string, unknown>;
    const keys = Object.keys(operation).sort().join(",");
    if (typeof operation.selector !== "string" || !SELECTOR_KEYS.has(operation.selector)) {
      throw new ApiError("unsupported_selector", 400, "The configuration selector is not editable through operator/v2.");
    }
    if (seen.has(operation.selector)) invalid("Each configuration selector may appear only once.");
    seen.add(operation.selector);
    if (operation.op === "set") {
      if (keys !== "op,selector,value") invalid("A set operation requires exactly op, selector and value.");
      validateScalar(operation.selector, operation.value);
      return { op: "set", selector: operation.selector, value: operation.value };
    }
    if (operation.op === "unset") {
      if (keys !== "op,selector") invalid("An unset operation requires exactly op and selector.");
      return { op: "unset", selector: operation.selector };
    }
    throw new ApiError("unsupported_selector", 400, "Only set and unset configuration operations are served on operator/v2.");
  });
  return { expectedRevision: body.expectedRevision, operations };
}

/** Apply validated scalar operations to manifest JSON text. Exported for contract tests. */
export function applyConfigPatchOperations(currentContent: string, operations: readonly ConfigPatchOperation[]): string {
  let document: unknown;
  try {
    document = JSON.parse(currentContent);
  } catch {
    throw new ApiError("source_corrupt", 503, "The service configuration is not valid JSON.");
  }
  if (!document || typeof document !== "object" || Array.isArray(document)) {
    throw new ApiError("source_corrupt", 503, "The service configuration is not a JSON object.");
  }
  const root = document as Record<string, unknown>;
  for (const operation of operations) {
    const keys = operation.selector.split(".");
    let parent: Record<string, unknown> = root;
    for (const key of keys.slice(0, -1)) {
      const child = parent[key];
      if (child === undefined || child === null) {
        if (operation.op === "unset") { parent = {}; break; }
        parent[key] = {};
      } else if (typeof child !== "object" || Array.isArray(child)) {
        throw new ApiError("validation_failed", 422, "The configuration selector parent is not an object.");
      }
      parent = parent[key] as Record<string, unknown>;
    }
    const leaf = keys[keys.length - 1];
    if (operation.op === "set") parent[leaf] = operation.value;
    else delete parent[leaf];
  }
  return `${JSON.stringify(root, null, 2)}\n`;
}

function patchContext(input: { workspaceRoot: string; servicesRoot: string; serviceRoot: string }): string {
  return digest({
    kind: "config-patch",
    workspaceRoot: path.resolve(input.workspaceRoot),
    servicesRoot: path.resolve(input.servicesRoot),
    serviceRoot: path.resolve(input.serviceRoot),
  });
}

function previewDirectory(workspaceRoot: string): string {
  return path.join(workspaceRoot, ".service-lasso", "operator-v2", "config-patch");
}

function previewPath(workspaceRoot: string, previewId: string): string {
  if (!CONFIG_PATCH_PREVIEW_ID_PATTERN.test(previewId)) {
    throw new ApiError("binding_stale", 409, "The configuration preview is unavailable.");
  }
  return path.join(previewDirectory(workspaceRoot), `${previewId}.json`);
}

function isStoredPreview(value: unknown): value is StoredConfigPatchPreview {
  if (!value || typeof value !== "object" || Array.isArray(value)) return false;
  const record = value as Partial<StoredConfigPatchPreview>;
  return record.version === 1
    && typeof record.context === "string"
    && typeof record.serviceId === "string"
    && Array.isArray(record.operations)
    && typeof record.currentHash === "string" && /^[a-f0-9]{64}$/u.test(record.currentHash)
    && typeof record.draftHash === "string" && /^[a-f0-9]{64}$/u.test(record.draftHash)
    && typeof record.definitionRevision === "string"
    && typeof record.expiresAt === "string";
}

async function writePreview(workspaceRoot: string, previewId: string, stored: StoredConfigPatchPreview): Promise<void> {
  const directory = previewDirectory(workspaceRoot);
  const entries = await readdir(directory).catch((error: NodeJS.ErrnoException) => {
    if (error.code === "ENOENT") return [] as string[];
    throw error;
  });
  let active = 0;
  for (const entry of entries) {
    if (!/^config-patch-[a-f0-9-]{36}\.json$/u.test(entry)) continue;
    const file = path.join(directory, entry);
    const previous = (await readPrivateJson(workspaceRoot, file).catch(() => null)) as StoredConfigPatchPreview | null;
    if (!previous || Date.parse(previous.expiresAt) <= Date.now()) await rm(file, { force: true });
    else active += 1;
  }
  if (active >= 64) throw new ApiError("dependency_blocked", 429, "Configuration preview capacity reached.");
  await writePrivateJson(workspaceRoot, previewPath(workspaceRoot, previewId), stored);
}

async function readCurrentContent(service: DiscoveredService): Promise<string> {
  return await readFile(service.manifestPath, "utf8").catch(() => {
    throw new ApiError("source_unavailable", 503, "The service configuration is unavailable.");
  });
}

/** Re-derive the draft from the current bytes and prove nothing drifted since preview. */
async function boundDraft(service: DiscoveredService, stored: StoredConfigPatchPreview): Promise<string> {
  const currentContent = await readCurrentContent(service);
  if (sha256(currentContent) !== stored.currentHash) {
    throw new ApiError("revision_conflict", 409, "The current service configuration changed.");
  }
  const draft = applyConfigPatchOperations(currentContent, stored.operations);
  if (sha256(draft) !== stored.draftHash) {
    throw new ApiError("revision_conflict", 409, "The configuration draft changed.");
  }
  return draft;
}

function bindConfigPatchFacade(input: {
  service: DiscoveredService;
  workspaceRoot: string;
  servicesRoot: string;
  previewId: string;
  stored: StoredConfigPatchPreview;
  actor: string;
}): McpGuardedActionFacade {
  const { service, workspaceRoot, servicesRoot, previewId, stored, actor } = input;
  const serviceId = service.manifest.id;
  const revision = `config-patch-${digest({
    context: stored.context,
    serviceId,
    operations: stored.operations,
    currentHash: stored.currentHash,
    draftHash: stored.draftHash,
  })}`;
  const stable = () => CONFIG_PATCH_PREVIEW_ID_PATTERN.test(previewId)
    && stored.serviceId === serviceId
    && stored.context === patchContext({ workspaceRoot, servicesRoot, serviceRoot: service.serviceRoot })
    && Date.parse(stored.expiresAt) > Date.now();
  return {
    preflight: async () => {
      let executable = stable();
      if (executable) {
        try { await boundDraft(service, stored); } catch { executable = false; }
      }
      return {
        action: CONFIG_PATCH_ACTION,
        targets: [serviceId],
        effects: [CONFIG_PATCH_EFFECT],
        executable,
        skippedReason: executable ? null : "revision_conflict",
        revision,
        contextRevision: revision,
      };
    },
    execute: async (_action, parameters, approved) => {
      if (parameters.serviceId !== previewId || approved.revision !== revision || !stable()) {
        throw new ApiError("binding_stale", 409, "The configuration preview is stale.");
      }
      const definitionRevision = await buildServiceMutationDefinitionRevision(service);
      if (definitionRevision !== stored.definitionRevision) {
        throw new ApiError("revision_conflict", 409, "The service definition revision changed.");
      }
      const draft = await boundDraft(service, stored);
      const saved = await saveServiceConfigDocument(service, workspaceRoot, {
        content: draft,
        actor,
        reason: `operator/v2 config_patch ${stored.operations.map((operation) => operation.selector).join(",")}`.slice(0, 500),
      });
      await appendAuditEvent({
        serviceRoot: service.serviceRoot,
        source: "runtime-api",
        action: "service.config.save",
        actor,
        subject: "server.json",
        serviceId,
        method: "POST",
        routeTemplate: "/api/operator/v2/services/:serviceId/execute",
        outcome: "success",
        statusCode: 200,
        summary: "Applied an operator/v2 configuration edit.",
        reason: saved.backup.reason,
        relatedRevisionId: saved.backup.id,
        metadata: {
          configPath: saved.backup.path,
          previousHash: saved.backup.previousHash,
          currentHash: saved.backup.currentHash,
          validationStatus: saved.backup.validationStatus,
          selectors: stored.operations.map((operation) => operation.selector),
        },
      });
      const state = getLifecycleState(serviceId);
      return {
        ok: true,
        status: "succeeded",
        targets: [serviceId],
        effects: [CONFIG_PATCH_EFFECT],
        summary: "Applied the confirmed service configuration edit.",
        resultingState: [{ serviceId, installed: state.installed, configured: state.configured, running: state.running }],
      };
    },
  };
}

export interface OperatorV2ConfigPatchContext {
  service: DiscoveredService;
  workspaceRoot: string;
  servicesRoot: string;
  authorization: McpHttpAuthorization;
  actor: string;
}

export async function handleOperatorV2ConfigPatchPreview(input: OperatorV2ConfigPatchContext & {
  body: unknown;
  generation: string;
  modelEpoch: string;
}) {
  const { service, workspaceRoot, servicesRoot, authorization, actor } = input;
  await assertMcpGuardedActionAuthorization({ workspaceRoot, operatingMode: "guarded", authorization, action: CONFIG_PATCH_ACTION });
  const body = parseConfigPatchPreviewBody(input.body);
  const definitionRevision = await buildServiceMutationDefinitionRevision(service);
  if (body.expectedRevision !== definitionRevision) {
    throw new ApiError("revision_conflict", 409, "The service definition revision is stale.");
  }
  const currentContent = await readCurrentContent(service);
  const draft = applyConfigPatchOperations(currentContent, body.operations);
  if (draft === applyConfigPatchOperations(currentContent, [])) {
    throw new ApiError("validation_failed", 422, "The configuration edit does not change the service configuration.");
  }
  const previewId = `config-patch-${randomUUID()}`;
  const stored: StoredConfigPatchPreview = {
    version: 1,
    context: patchContext({ workspaceRoot, servicesRoot, serviceRoot: service.serviceRoot }),
    serviceId: service.manifest.id,
    operations: body.operations,
    currentHash: sha256(currentContent),
    draftHash: sha256(draft),
    definitionRevision,
    expiresAt: new Date(Date.now() + CONFIG_PATCH_PREVIEW_TTL_MS).toISOString(),
  };
  await writePreview(workspaceRoot, previewId, stored);
  const facade = bindConfigPatchFacade({ service, workspaceRoot, servicesRoot, previewId, stored, actor });
  const preview = await invokeMcpGuardedAction({
    workspaceRoot,
    operatingMode: "guarded",
    authorization,
    facade,
    action: CONFIG_PATCH_ACTION,
    parameters: { serviceId: previewId, execute: false },
  });
  if (!preview.preflight.executable || !preview.confirmation.id || !preview.confirmation.confirmationPhrase) {
    throw new ApiError("revision_conflict", 409, "The configuration plan is stale.");
  }
  return buildOperatorV2Preview({
    serviceId: service.manifest.id,
    actionId: CONFIG_PATCH_ACTION,
    definitionRevision,
    expectedRevision: definitionRevision,
    generation: input.generation,
    modelEpoch: input.modelEpoch,
    planId: preview.preflight.planId,
    targets: [service.manifest.id],
    effects: [CONFIG_PATCH_EFFECT],
    confirmationId: preview.confirmation.id,
    confirmationPhrase: preview.confirmation.confirmationPhrase,
    confirmationExpiresAt: preview.confirmation.expiresAt ?? stored.expiresAt,
    expiresAt: preview.confirmation.expiresAt ?? stored.expiresAt,
  });
}

export async function handleOperatorV2ConfigPatchExecute(input: OperatorV2ConfigPatchContext & {
  operationService: McpOperationService;
  body: { planId: string; idempotencyKey: string; confirmationId: string; confirmationResponse: string; expectedRevision: string };
}) {
  const { service, workspaceRoot, servicesRoot, authorization, actor, operationService, body } = input;
  await assertMcpGuardedActionAuthorization({ workspaceRoot, operatingMode: "guarded", authorization, action: CONFIG_PATCH_ACTION });
  const requestFingerprint = operatorV2MutationRequestFingerprint(body, authorization, {
    workspaceRoot: path.resolve(workspaceRoot),
    servicesRoot: path.resolve(servicesRoot),
    serviceId: service.manifest.id,
  });
  const existing = await operationService.findGuardedExecutionClaim({
    authorization,
    action: CONFIG_PATCH_ACTION,
    requestFingerprint,
    guardedExecutionId: guardedActionExecutionId(authorization.actor.actorId, authorization.actor.clientId, body.idempotencyKey),
  });
  if (existing) return { kind: "accepted" as const, operation: buildOperatorV2Operation(existing.operation) };
  const binding = await readGuardedConfirmationPlan({
    workspaceRoot,
    authorization,
    action: CONFIG_PATCH_ACTION,
    confirmationId: body.confirmationId,
    confirmationPhrase: body.confirmationResponse,
    planId: body.planId,
  });
  const previewId = binding.parameters.serviceId ?? "";
  if (!CONFIG_PATCH_PREVIEW_ID_PATTERN.test(previewId)) {
    throw new ApiError("binding_stale", 409, "The configuration preview is unavailable.");
  }
  const stored = (await readPrivateJson(workspaceRoot, previewPath(workspaceRoot, previewId))) as unknown;
  if (!isStoredPreview(stored)
    || stored.context !== patchContext({ workspaceRoot, servicesRoot, serviceRoot: service.serviceRoot })
    || stored.serviceId !== service.manifest.id
    || stored.definitionRevision !== body.expectedRevision
    || Date.parse(stored.expiresAt) <= Date.now()) {
    throw new ApiError("binding_stale", 409, "The configuration preview is stale.");
  }
  await boundDraft(service, stored);
  const definitionRevision = await buildServiceMutationDefinitionRevision(service);
  if (definitionRevision !== stored.definitionRevision) {
    throw new ApiError("revision_conflict", 409, "The service definition revision changed.");
  }
  const facade = bindConfigPatchFacade({ service, workspaceRoot, servicesRoot, previewId, stored, actor });
  const parameters = {
    serviceId: previewId,
    execute: true as const,
    idempotencyKey: body.idempotencyKey,
    confirmationId: body.confirmationId,
    confirmationPhrase: body.confirmationResponse,
  };
  const preflight = await preflightMcpGuardedActionExecution({
    workspaceRoot,
    operatingMode: "guarded",
    authorization,
    facade,
    action: CONFIG_PATCH_ACTION,
    parameters,
    hasDurableClaim: (guardedExecutionId) => operationService.hasGuardedExecutionClaim({ authorization, guardedExecutionId }),
  });
  const submission = await operationService.submit({
    authorization,
    action: CONFIG_PATCH_ACTION,
    targetIds: [service.manifest.id],
    cancellationSupported: false,
    guardedExecutionId: preflight.guardedExecutionId,
    requestFingerprint,
    alwaysAccept: true,
    deduplicateByGuardedExecution: true,
    execute: (signal, reportProgress, correlationId) => invokeMcpGuardedAction({
      workspaceRoot,
      operatingMode: "guarded",
      authorization,
      facade,
      action: CONFIG_PATCH_ACTION,
      parameters,
      signal,
      reportProgress,
      correlationId,
    }),
  });
  if (submission.kind !== "accepted") {
    throw new ApiError("invalid_request", 400, "Durable configuration submission was not accepted.");
  }
  return { kind: "accepted" as const, operation: buildOperatorV2Operation(submission.payload.operation) };
}
