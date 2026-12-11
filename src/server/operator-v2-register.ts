import { createHash, randomUUID } from "node:crypto";
import { readdir, rm } from "node:fs/promises";
import path from "node:path";
import { appendAuditEvent } from "../runtime/audit/store.js";
import type { PermissionActor } from "../runtime/permissions/enforcement.js";
import type { McpGuardedActionFacade } from "../runtime/operator/mcp-guarded-actions.js";
import {
  invokeMcpGuardedAction,
  preflightMcpGuardedActionExecution,
  readGuardedConfirmationPlan,
} from "../runtime/operator/mcp-guarded-actions.js";
import {
  findReleasedServiceRegistrationReplay,
  listApprovedReleaseRepositories,
  parseReleasedServiceSelection,
  previewReleasedServiceRegistration,
  readRemoteServiceRegistrationOperation,
  registerReleasedService,
  releasedServiceRegistrationOperationId,
  releasedServiceRegistrationRequestFingerprint,
  type ReleaseRegistrationSource,
  type ReleasedServiceSelection,
  type RemoteServiceRegistrationOperation,
  type RemoteServiceRegistrationRequest,
} from "../runtime/operator/remote-service-registration.js";
import type { McpHttpAuthorization } from "../runtime/operator/mcp-auth.js";
import { readPrivateJson, writePrivateJson } from "../runtime/security/private-json.js";
import { buildOperatorV2Operation, type OperatorV2Operation } from "./operator-v2.js";
import { ApiError, toApiErrorBody } from "./errors.js";

/**
 * Registration reuses the existing `service_install` guarded confirmation
 * policy. It is the closest sensitive policy to the v1 service-registration
 * permission (`service:configure`) and keeps the confirmation machinery
 * identical to the catalog install flow.
 */
const REGISTER_GUARDED_ACTION = "service_install" as const;
const PREVIEW_TTL_MS = 300_000;
const MAX_PREVIEWS = 64;
const OPERATION_RETENTION_MS = 24 * 60 * 60 * 1_000;

export interface OperatorV2RegisterContext {
  workspaceRoot: string;
  servicesRoot: string;
  generation: string;
  /** Test-only loopback release source; absent in production so the revision is unchanged. */
  releaseSource?: ReleaseRegistrationSource;
}

interface StoredRegisterPreview {
  version: 1;
  context: string;
  revision: string;
  selection: ReleasedServiceSelection & { serviceId: string; version: string | null };
  expiresAt: string;
}

export type RegisterReleasedService = typeof registerReleasedService;

const digest = (value: unknown) => createHash("sha256").update(JSON.stringify(value)).digest("hex");
const contextDigest = (context: OperatorV2RegisterContext) =>
  digest({
    ...context,
    workspaceRoot: path.resolve(context.workspaceRoot),
    servicesRoot: path.resolve(context.servicesRoot),
  });

/** Stable policy revision, intentionally independent of the caller's selection. */
export function registrationRevision(context: OperatorV2RegisterContext): string {
  return `register-${digest({ context: contextDigest(context), allowlist: listApprovedReleaseRepositories() })}`;
}

function previewPath(context: OperatorV2RegisterContext, id: string) {
  if (!/^register-[a-f0-9-]{36}$/.test(id)) throw new ApiError("invalid_request", 400, "Invalid registration preview identity.");
  return path.join(context.workspaceRoot, ".service-lasso", "operator-v2", "register", `${id}.json`);
}

function projectRegistrationSelection(stored: StoredRegisterPreview) {
  return {
    repo: stored.selection.repo,
    tag: stored.selection.tag,
    expectedCommit: stored.selection.expectedCommit,
    expectedManifestSha256: stored.selection.expectedManifestSha256,
    targetServiceId: stored.selection.serviceId,
  };
}

interface BindOptions {
  actor?: PermissionActor;
  idempotencyKey?: string;
  register?: RegisterReleasedService;
  onOperation?: (operation: RemoteServiceRegistrationOperation) => void;
  onError?: (error: unknown) => void;
}

function bind(context: OperatorV2RegisterContext, previewId: string, stored: StoredRegisterPreview, options: BindOptions = {}) {
  const revision = stored.revision;
  const selection = stored.selection;
  const facade: McpGuardedActionFacade = {
    async preflight(action, parameters) {
      if (
        action !== REGISTER_GUARDED_ACTION ||
        parameters.serviceId !== previewId ||
        Object.keys(parameters).some((key) => key !== "serviceId") ||
        stored.context !== contextDigest(context) ||
        Date.parse(stored.expiresAt) <= Date.now()
      )
        throw new ApiError("binding_stale", 409, "Registration preview is stale.");
      return {
        action,
        targets: [selection.serviceId],
        effects: ["service_registration"],
        executable: true,
        skippedReason: null,
        revision,
        contextRevision: revision,
      };
    },
    async execute(action, parameters, approved) {
      const current = await facade.preflight(action, parameters);
      if (JSON.stringify(current) !== JSON.stringify(approved)) throw new ApiError("binding_stale", 409, "Registration preview changed.");
      if (!options.actor || !options.idempotencyKey) throw new ApiError("invalid_request", 400, "Registration execute binding is unavailable.");
      const request: RemoteServiceRegistrationRequest = {
        ...selection,
        idempotencyKey: options.idempotencyKey,
      };
      try {
        const operation = await (options.register ?? registerReleasedService)({
          workspaceRoot: context.workspaceRoot,
          servicesRoot: context.servicesRoot,
          actor: options.actor,
          request,
          ...(context.releaseSource ? { releaseSource: context.releaseSource } : {}),
        });
        options.onOperation?.(operation);
        const ok = operation.status === "completed";
        return {
          ok,
          status: ok ? "succeeded" : "failed",
          targets: [selection.serviceId],
          effects: ["service_registration"],
          summary: ok ? "Released service registered." : operation.errorCode ?? "Released service registration did not complete.",
          resultingState: [{ serviceId: selection.serviceId, installed: ok, configured: false, running: false }],
        };
      } catch (error) {
        options.onError?.(error);
        throw error;
      }
    },
  };
  return {
    previewId,
    parameters: { serviceId: previewId },
    revision,
    selection: projectRegistrationSelection(stored),
    facade,
    expiresAt: stored.expiresAt,
  };
}

export async function prepareOperatorV2RegisterPreview(
  context: OperatorV2RegisterContext,
  input: { expectedRevision: string } & ReleasedServiceSelection,
  persist = true,
) {
  const revision = registrationRevision(context);
  if (input.expectedRevision !== revision) throw new ApiError("revision_conflict", 409, "Registration policy revision changed.");
  const selection = parseReleasedServiceSelection({
    repo: input.repo,
    tag: input.tag,
    expectedCommit: input.expectedCommit,
    expectedManifestSha256: input.expectedManifestSha256,
  });
  const resolved = await previewReleasedServiceRegistration(selection, context.releaseSource);
  const previewId = `register-${randomUUID()}`;
  const stored: StoredRegisterPreview = {
    version: 1,
    context: contextDigest(context),
    revision,
    selection: { ...selection, serviceId: resolved.serviceId, version: resolved.version },
    expiresAt: new Date(Date.now() + PREVIEW_TTL_MS).toISOString(),
  };
  if (persist) {
    const directory = path.dirname(previewPath(context, previewId));
    const entries = await readdir(directory).catch((error: NodeJS.ErrnoException) => {
      if (error.code === "ENOENT") return [];
      throw error;
    });
    let active = 0;
    for (const entry of entries) {
      if (!/^register-[a-f0-9-]{36}\.json$/.test(entry)) continue;
      const file = path.join(directory, entry);
      const previous = (await readPrivateJson(context.workspaceRoot, file)) as StoredRegisterPreview | null;
      if (previous && Date.parse(previous.expiresAt) <= Date.now()) await rm(file);
      else active++;
    }
    if (active >= MAX_PREVIEWS) throw new ApiError("dependency_blocked", 429, "Registration preview capacity reached.");
    await writePrivateJson(context.workspaceRoot, previewPath(context, previewId), stored);
  }
  return bind(context, previewId, stored);
}

export async function restoreOperatorV2RegisterPreview(
  context: OperatorV2RegisterContext,
  previewId: string,
  options: BindOptions = {},
) {
  const stored = (await readPrivateJson(context.workspaceRoot, previewPath(context, previewId))) as StoredRegisterPreview | null;
  if (
    !stored ||
    stored.version !== 1 ||
    stored.context !== contextDigest(context) ||
    !stored.selection ||
    !/^@?[A-Za-z0-9][A-Za-z0-9._-]{0,127}$/.test(stored.selection.serviceId) ||
    !/^[a-f0-9]{64}$/.test(stored.selection.expectedManifestSha256)
  )
    throw new ApiError("binding_stale", 409, "Registration preview is unavailable.");
  return bind(context, previewId, stored, options);
}

/** Maps a v1 durable registration record into the operator/v2 operation shape. */
export function projectOperatorV2RegistrationOperation(operation: RemoteServiceRegistrationOperation): OperatorV2Operation {
  const succeeded = operation.status === "completed";
  const conflict = operation.status === "conflict";
  const status = succeeded ? "succeeded" : conflict ? "failed" : "unknown_after_crash";
  const phase = succeeded ? "completed" : conflict ? "failed" : "unknown_after_crash";
  const updatedAt = operation.completedAt ?? operation.createdAt;
  const parsedUpdatedAt = Date.parse(updatedAt);
  return buildOperatorV2Operation({
    operationId: operation.id,
    action: "service_registration",
    targetIds: [operation.serviceId],
    status,
    phase,
    outcome: status,
    correlationId: `service-registration-${operation.id}`,
    createdAt: operation.createdAt,
    updatedAt,
    expiresAt: new Date((Number.isFinite(parsedUpdatedAt) ? parsedUpdatedAt : Date.now()) + OPERATION_RETENTION_MS).toISOString(),
    cancellationSupported: false,
  });
}

async function auditRegistrationOperation(
  workspaceRoot: string,
  actor: PermissionActor,
  operation: RemoteServiceRegistrationOperation,
): Promise<void> {
  await appendAuditEvent({
    workspaceRoot,
    source: "runtime-api",
    action: "runtime.importService",
    actor: actor.id,
    subject: operation.serviceId,
    method: "POST",
    routeTemplate: "/api/operator/v2/register/execute",
    outcome: operation.status === "completed" ? "success" : "failure",
    statusCode: operation.replayed ? 200 : operation.status === "completed" ? 201 : 409,
    summary: operation.replayed ? "Replayed service registration operation." : "Recorded service registration operation.",
    reason: operation.errorCode,
  });
}

export interface OperatorV2RegisterRouteDependencies {
  context: OperatorV2RegisterContext;
  authorization: McpHttpAuthorization;
  actor: PermissionActor;
  permitted: boolean;
  mode: "availability" | "preview" | "execute";
  body?: unknown;
  enforceRegistration: (confirmed: boolean) => void | Promise<void>;
  register?: RegisterReleasedService;
}

function exactBody(value: unknown, executing: boolean): Record<string, string> {
  if (!value || typeof value !== "object" || Array.isArray(value))
    throw new ApiError("invalid_request", 400, "A service registration object is required.");
  const body = value as Record<string, unknown>;
  const keys = executing
    ? ["planId", "expectedRevision", "idempotencyKey", "confirmationId", "confirmationResponse"]
    : ["expectedRevision", "repo", "tag", "expectedCommit", "expectedManifestSha256"];
  if (
    Object.keys(body).length !== keys.length ||
    keys.some((key) => typeof body[key] !== "string" || !body[key] || (body[key] as string).length > 200) ||
    Object.keys(body).some((key) => !keys.includes(key))
  )
    throw new ApiError("invalid_request", 400, "Invalid service registration fields.");
  return body as Record<string, string>;
}

export async function handleOperatorV2Register(input: OperatorV2RegisterRouteDependencies) {
  const { context, authorization } = input;
  if (input.mode === "availability") {
    return {
      availability: {
        supported: true,
        available: input.permitted,
        reasonCode: input.permitted ? null : "permission_denied",
      },
      expectedRevision: registrationRevision(context),
      allowlist: listApprovedReleaseRepositories().map((repo) => ({ repo })),
    };
  }
  if (!input.permitted) throw new ApiError("permission_denied", 403, "Registration permission is required.");
  if (input.mode === "preview") {
    const body = exactBody(input.body, false);
    await input.enforceRegistration(false);
    const prepared = await prepareOperatorV2RegisterPreview(context, {
      expectedRevision: body.expectedRevision,
      repo: body.repo,
      tag: body.tag,
      expectedCommit: body.expectedCommit,
      expectedManifestSha256: body.expectedManifestSha256,
    });
    const preview = await invokeMcpGuardedAction({
      workspaceRoot: context.workspaceRoot,
      operatingMode: "guarded",
      authorization,
      facade: prepared.facade,
      action: REGISTER_GUARDED_ACTION,
      parameters: { ...prepared.parameters, execute: false },
    });
    if (!preview.preflight.executable) throw new ApiError("dependency_blocked", 422, "Registration is unavailable.");
    return {
      planId: preview.preflight.planId,
      expectedRevision: prepared.revision,
      selection: prepared.selection,
      confirmation: {
        required: true,
        id: preview.confirmation.id,
        phraseKey: preview.confirmation.confirmationPhrase,
      },
      expiresAt: prepared.expiresAt,
    };
  }

  const body = exactBody(input.body, true);
  let executed: RemoteServiceRegistrationOperation | undefined;
  let executionError: unknown;
  try {
    const binding = await readGuardedConfirmationPlan({
      workspaceRoot: context.workspaceRoot,
      authorization,
      action: REGISTER_GUARDED_ACTION,
      confirmationId: body.confirmationId,
      confirmationPhrase: body.confirmationResponse,
      planId: body.planId,
    });
    const prepared = await restoreOperatorV2RegisterPreview(context, binding.parameters.serviceId ?? "", {
      actor: input.actor,
      idempotencyKey: body.idempotencyKey,
      register: input.register,
      onOperation: (operation) => { executed = operation; },
      onError: (error) => { executionError = error; },
    });
    if (prepared.revision !== body.expectedRevision)
      throw new ApiError("revision_conflict", 409, "Registration policy revision changed.");
    const replay = await findReleasedServiceRegistrationReplay({
      workspaceRoot: context.workspaceRoot,
      actor: input.actor,
      idempotencyKey: body.idempotencyKey,
    });
    if (replay) {
      if (replay.requestFingerprint !== releasedServiceRegistrationRequestFingerprint({
        repo: prepared.selection.repo,
        tag: prepared.selection.tag,
        expectedCommit: prepared.selection.expectedCommit,
        expectedManifestSha256: prepared.selection.expectedManifestSha256,
      })) {
        throw new ApiError("idempotency_key_reused", 409, "The idempotency key was already used for a different registration request.");
      }
      if (replay.operation.status !== "unknown") {
        await auditRegistrationOperation(context.workspaceRoot, input.actor, replay.operation);
        return { kind: "accepted" as const, operation: projectOperatorV2RegistrationOperation(replay.operation) };
      }
      // Reconciling an interrupted registration writes the services root again,
      // so it passes the same sensitive permission gate as a first execute.
      await input.enforceRegistration(true);
      const reconciled = await (input.register ?? registerReleasedService)({
        workspaceRoot: context.workspaceRoot,
        servicesRoot: context.servicesRoot,
        actor: input.actor,
        ...(context.releaseSource ? { releaseSource: context.releaseSource } : {}),
        request: {
          repo: prepared.selection.repo,
          tag: prepared.selection.tag,
          expectedCommit: prepared.selection.expectedCommit,
          expectedManifestSha256: prepared.selection.expectedManifestSha256,
          idempotencyKey: body.idempotencyKey,
        },
      });
      await auditRegistrationOperation(context.workspaceRoot, input.actor, reconciled);
      return { kind: "accepted" as const, operation: projectOperatorV2RegistrationOperation(reconciled) };
    }
    const parameters = {
      ...prepared.parameters,
      execute: true,
      idempotencyKey: body.idempotencyKey,
      confirmationId: body.confirmationId,
      confirmationPhrase: body.confirmationResponse,
    };
    await preflightMcpGuardedActionExecution({
      workspaceRoot: context.workspaceRoot,
      operatingMode: "guarded",
      authorization,
      facade: prepared.facade,
      action: REGISTER_GUARDED_ACTION,
      parameters,
    });
    await input.enforceRegistration(true);
    await invokeMcpGuardedAction({
      workspaceRoot: context.workspaceRoot,
      operatingMode: "guarded",
      authorization,
      facade: prepared.facade,
      action: REGISTER_GUARDED_ACTION,
      parameters,
    });
    if (executionError) throw executionError;
    const operation = executed ?? await readRemoteServiceRegistrationOperation({
      workspaceRoot: context.workspaceRoot,
      actor: input.actor,
      operationId: releasedServiceRegistrationOperationId(input.actor.id, body.idempotencyKey),
    });
    await auditRegistrationOperation(context.workspaceRoot, input.actor, operation);
    return { kind: "accepted" as const, operation: projectOperatorV2RegistrationOperation(operation) };
  } catch (error) {
    const body = toApiErrorBody(error);
    await appendAuditEvent({
      workspaceRoot: context.workspaceRoot,
      source: "runtime-api",
      action: "runtime.importService",
      actor: input.actor.id,
      subject: "service_registration",
      method: "POST",
      routeTemplate: "/api/operator/v2/register/execute",
      outcome: "failure",
      statusCode: body.statusCode,
      summary: "Failed to register released service.",
      reason: body.error,
    }).catch(() => undefined);
    throw error;
  }
}
