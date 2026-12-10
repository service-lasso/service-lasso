import { createHash, randomUUID } from "node:crypto";
import { readdir, readFile, rm } from "node:fs/promises";
import path from "node:path";
import type { DiscoveredService } from "../contracts/service.js";
import { appendAuditEvent } from "../runtime/audit/store.js";
import { redactDiagnosticsValue } from "../runtime/diagnostics/bundle.js";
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
import {
  listServiceConfigRevisions,
  saveServiceConfigDocument,
} from "../runtime/operator/service-config-editor.js";
import type { ConfigDriftReport } from "../runtime/operator/config-drift.js";
import { readPrivateJson, writePrivateJson } from "../runtime/security/private-json.js";
import { buildServiceMutationDefinitionRevision } from "../runtime/setup/definition-revision.js";
import { buildOperatorV2Operation, type OperatorV2Page } from "./operator-v2.js";
import { operatorV2MutationRequestFingerprint } from "./operator-v2-fleet.js";
import { projectionPage, publicProjectionText } from "./operator-v2-projections.js";
import { ApiError } from "./errors.js";

const RESTORE_ACTION = "service_configure" as const;
const RESTORE_EFFECT = "materialize_config";
const RESTORE_PREVIEW_TTL_MS = 300_000;
const CONFIG_REVISION_ID_PATTERN = /^[A-Za-z0-9._-]{1,128}$/u;
const CONFIG_PREVIEW_ID_PATTERN = /^config-restore-[a-f0-9-]{36}$/u;
const MAX_DIFF_LINES = 400;
const MAX_DIFF_LINE_CHARS = 4096;
const MAX_DIFF_INPUT_LINES = 2000;
const REDACTED = "[redacted]";

export type ConfigDiffKind = "context" | "added" | "removed";

export interface ConfigRevisionProjection {
  revisionId: string;
  createdAt: string;
  actor: string;
  reason: string | null;
  previousHash: string;
  currentHash: string;
  validationStatus: string;
}

export interface ConfigBackupsProjection {
  serviceId: string;
  revisions: ConfigRevisionProjection[];
  page: { nextCursor: string | null };
  currentHash: string;
}

export interface ConfigDiffLine {
  kind: ConfigDiffKind;
  text: string;
}

export interface ConfigDiffProjection {
  serviceId: string;
  revisionId: string;
  backupHash: string;
  currentHash: string;
  lines: ConfigDiffLine[];
  truncated: boolean;
}

export interface ConfigDriftProjection {
  serviceId: string;
  checkedAt: string;
  configured: boolean;
  summary: ConfigDriftReport["summary"];
  files: Array<{
    path: string;
    status: string;
    desiredHash: string | null;
    currentHash: string | null;
    desiredSize: number | null;
    currentSize: number | null;
    desiredPreview: string | null;
    currentPreview: string | null;
  }>;
}

interface StoredRestorePreview {
  version: 1;
  context: string;
  serviceId: string;
  revisionId: string;
  backupHash: string;
  currentHash: string;
  definitionRevision: string;
  expiresAt: string;
}

function sha256(content: string): string {
  return createHash("sha256").update(content).digest("hex");
}

function digest(value: unknown): string {
  return createHash("sha256").update(JSON.stringify(value)).digest("hex");
}

function bounded(value: string, max: number): string {
  return value.length > max ? value.slice(0, max) : value;
}

function isSensitiveKey(key: string): boolean {
  return redactDiagnosticsValue("probe", key) !== "probe";
}

/** Redact one config-history line using the v2 sensitive-key and value rules. */
export function redactConfigHistoryLine(line: string): string {
  const jsonValue = /^(\s*"((?:[^"\\]|\\.)*)"\s*:\s*)(.*?)(,?)\s*$/u.exec(line);
  if (jsonValue && isSensitiveKey(jsonValue[2])) {
    return `${jsonValue[1]}"${REDACTED}"${jsonValue[4]}`;
  }
  const assignment = /^(\s*([A-Za-z_][A-Za-z0-9_.-]*)\s*[:=]\s*)(.*)$/u.exec(line);
  if (assignment && isSensitiveKey(assignment[2])) {
    return `${assignment[1]}${REDACTED}`;
  }
  return String(redactDiagnosticsValue(line));
}

function configLines(content: string): string[] {
  const normalized = content.replace(/\r\n/gu, "\n").split("\n");
  if (normalized.length > 0 && normalized[normalized.length - 1] === "") normalized.pop();
  return normalized;
}

function diffLines(backup: string[], current: string[]): Array<{ kind: ConfigDiffKind; text: string }> {
  const rows = backup.length;
  const columns = current.length;
  const table = Array.from({ length: rows + 1 }, () => new Uint32Array(columns + 1));
  for (let row = rows - 1; row >= 0; row -= 1) {
    for (let column = columns - 1; column >= 0; column -= 1) {
      table[row][column] = backup[row] === current[column]
        ? table[row + 1][column + 1] + 1
        : Math.max(table[row + 1][column], table[row][column + 1]);
    }
  }
  const output: Array<{ kind: ConfigDiffKind; text: string }> = [];
  let row = 0;
  let column = 0;
  while (row < rows && column < columns) {
    if (backup[row] === current[column]) {
      output.push({ kind: "context", text: backup[row] });
      row += 1;
      column += 1;
    } else if (table[row + 1][column] >= table[row][column + 1]) {
      output.push({ kind: "removed", text: backup[row] });
      row += 1;
    } else {
      output.push({ kind: "added", text: current[column] });
      column += 1;
    }
  }
  while (row < rows) {
    output.push({ kind: "removed", text: backup[row] });
    row += 1;
  }
  while (column < columns) {
    output.push({ kind: "added", text: current[column] });
    column += 1;
  }
  return output;
}

export function diffConfigContents(
  backupContent: string,
  currentContent: string,
): { lines: ConfigDiffLine[]; truncated: boolean; summary: { added: number; removed: number } } {
  let backup = configLines(backupContent).map(redactConfigHistoryLine);
  let current = configLines(currentContent).map(redactConfigHistoryLine);
  let truncated = false;
  if (backup.length > MAX_DIFF_INPUT_LINES) {
    backup = backup.slice(0, MAX_DIFF_INPUT_LINES);
    truncated = true;
  }
  if (current.length > MAX_DIFF_INPUT_LINES) {
    current = current.slice(0, MAX_DIFF_INPUT_LINES);
    truncated = true;
  }
  const operations = diffLines(backup, current);
  const summary = {
    added: operations.filter((entry) => entry.kind === "added").length,
    removed: operations.filter((entry) => entry.kind === "removed").length,
  };
  if (operations.length > MAX_DIFF_LINES) truncated = true;
  const lines = operations.slice(0, MAX_DIFF_LINES).map((entry) => {
    if (entry.text.length > MAX_DIFF_LINE_CHARS) truncated = true;
    return { kind: entry.kind, text: bounded(entry.text, MAX_DIFF_LINE_CHARS) };
  });
  return { lines, truncated, summary };
}

export async function buildConfigBackupsProjection(
  service: DiscoveredService,
  workspaceRoot: string,
  query: URLSearchParams,
  binding: string,
): Promise<ConfigBackupsProjection> {
  const revisions = await listServiceConfigRevisions(service, workspaceRoot);
  const rows: ConfigRevisionProjection[] = revisions.map((revision) => ({
    revisionId: bounded(revision.id, 128),
    createdAt: revision.createdAt,
    actor: publicProjectionText(revision.actor, 128),
    reason: revision.reason === null ? null : publicProjectionText(revision.reason, 512),
    previousHash: revision.previousHash,
    currentHash: revision.currentHash,
    validationStatus: revision.validationStatus,
  }));
  const page: OperatorV2Page<ConfigRevisionProjection> = projectionPage(rows, query, binding);
  const currentContent = await readFile(service.manifestPath, "utf8").catch(() => {
    throw new ApiError("source_unavailable", 503, "The service configuration is unavailable.");
  });
  return {
    serviceId: service.manifest.id,
    revisions: page.rows,
    page: { nextCursor: page.nextCursor },
    currentHash: sha256(currentContent),
  };
}

function requireRevisionId(value: string): string {
  if (!CONFIG_REVISION_ID_PATTERN.test(value)) {
    throw new ApiError("not_found", 404, "The requested configuration revision is not available.");
  }
  return value;
}

async function readRevisionContent(
  service: DiscoveredService,
  workspaceRoot: string,
  revisionId: string,
): Promise<string> {
  const revision = (await listServiceConfigRevisions(service, workspaceRoot)).find((entry) => entry.id === revisionId);
  if (!revision) throw new ApiError("not_found", 404, "The requested configuration revision is not available.");
  return revision.content;
}

export async function buildConfigDiffProjection(
  service: DiscoveredService,
  workspaceRoot: string,
  rawRevisionId: string,
): Promise<ConfigDiffProjection> {
  const revisionId = requireRevisionId(rawRevisionId);
  const backupContent = await readRevisionContent(service, workspaceRoot, revisionId);
  const currentContent = await readFile(service.manifestPath, "utf8").catch(() => {
    throw new ApiError("source_unavailable", 503, "The service configuration is unavailable.");
  });
  const diff = diffConfigContents(backupContent, currentContent);
  return {
    serviceId: service.manifest.id,
    revisionId,
    backupHash: sha256(backupContent),
    currentHash: sha256(currentContent),
    lines: diff.lines,
    truncated: diff.truncated,
  };
}

function projectionPreview(value: string | undefined): string | null {
  if (value === undefined) return null;
  return bounded(String(redactDiagnosticsValue(value)), 1024);
}

export function projectConfigDrift(report: ConfigDriftReport): ConfigDriftProjection {
  return {
    serviceId: report.serviceId,
    checkedAt: report.checkedAt,
    configured: report.configured,
    summary: { ...report.summary },
    files: report.files.map((file) => ({
      path: publicProjectionText(file.path, 512),
      status: file.status,
      desiredHash: file.desiredHash ?? null,
      currentHash: file.currentHash ?? null,
      desiredSize: file.desiredSize ?? null,
      currentSize: file.currentSize ?? null,
      desiredPreview: projectionPreview(file.desiredPreview),
      currentPreview: projectionPreview(file.currentPreview),
    })),
  };
}

function restoreContext(input: { workspaceRoot: string; servicesRoot: string; serviceRoot: string }): string {
  return digest({
    workspaceRoot: path.resolve(input.workspaceRoot),
    servicesRoot: path.resolve(input.servicesRoot),
    serviceRoot: path.resolve(input.serviceRoot),
  });
}

function previewDirectory(workspaceRoot: string): string {
  return path.join(workspaceRoot, ".service-lasso", "operator-v2", "config-restore");
}

function previewPath(workspaceRoot: string, previewId: string): string {
  if (!CONFIG_PREVIEW_ID_PATTERN.test(previewId)) {
    throw new ApiError("binding_stale", 409, "The configuration restore preview is unavailable.");
  }
  return path.join(previewDirectory(workspaceRoot), `${previewId}.json`);
}

function isStoredRestorePreview(value: unknown): value is StoredRestorePreview {
  if (!value || typeof value !== "object" || Array.isArray(value)) return false;
  const record = value as Partial<StoredRestorePreview>;
  return record.version === 1
    && typeof record.context === "string"
    && typeof record.serviceId === "string"
    && typeof record.revisionId === "string"
    && CONFIG_REVISION_ID_PATTERN.test(record.revisionId)
    && typeof record.backupHash === "string"
    && /^[a-f0-9]{64}$/u.test(record.backupHash)
    && typeof record.currentHash === "string"
    && /^[a-f0-9]{64}$/u.test(record.currentHash)
    && typeof record.definitionRevision === "string"
    && typeof record.expiresAt === "string";
}

async function writeRestorePreview(
  workspaceRoot: string,
  previewId: string,
  stored: StoredRestorePreview,
): Promise<void> {
  const directory = previewDirectory(workspaceRoot);
  const entries = await readdir(directory).catch((error: NodeJS.ErrnoException) => {
    if (error.code === "ENOENT") return [] as string[];
    throw error;
  });
  let active = 0;
  for (const entry of entries) {
    if (!/^config-restore-[a-f0-9-]{36}\.json$/u.test(entry)) continue;
    const file = path.join(directory, entry);
    const previous = (await readPrivateJson(workspaceRoot, file)) as StoredRestorePreview | null;
    if (previous && Date.parse(previous.expiresAt) <= Date.now()) await rm(file);
    else active += 1;
  }
  if (active >= 64) throw new ApiError("dependency_blocked", 429, "Configuration restore preview capacity reached.");
  await writePrivateJson(workspaceRoot, previewPath(workspaceRoot, previewId), stored);
}

export async function prepareConfigRestorePreview(
  service: DiscoveredService,
  workspaceRoot: string,
  servicesRoot: string,
  rawRevisionId: string,
): Promise<{
  previewId: string;
  stored: StoredRestorePreview;
  diffSummary: { added: number; removed: number };
}> {
  const revisionId = requireRevisionId(rawRevisionId);
  const backupContent = await readRevisionContent(service, workspaceRoot, revisionId);
  const currentContent = await readFile(service.manifestPath, "utf8").catch(() => {
    throw new ApiError("source_unavailable", 503, "The service configuration is unavailable.");
  });
  const definitionRevision = await buildServiceMutationDefinitionRevision(service);
  const previewId = `config-restore-${randomUUID()}`;
  const stored: StoredRestorePreview = {
    version: 1,
    context: restoreContext({ workspaceRoot, servicesRoot, serviceRoot: service.serviceRoot }),
    serviceId: service.manifest.id,
    revisionId,
    backupHash: sha256(backupContent),
    currentHash: sha256(currentContent),
    definitionRevision,
    expiresAt: new Date(Date.now() + RESTORE_PREVIEW_TTL_MS).toISOString(),
  };
  await writeRestorePreview(workspaceRoot, previewId, stored);
  return {
    previewId,
    stored,
    diffSummary: diffConfigContents(backupContent, currentContent).summary,
  };
}

async function restoreRevisionContent(
  service: DiscoveredService,
  workspaceRoot: string,
  stored: StoredRestorePreview,
): Promise<{ backupContent: string; currentContent: string }> {
  const revision = (await listServiceConfigRevisions(service, workspaceRoot))
    .find((entry) => entry.id === stored.revisionId);
  if (!revision) throw new ApiError("revision_conflict", 409, "The configuration backup changed.");
  const backupContent = revision.content;
  if (sha256(backupContent) !== stored.backupHash) {
    throw new ApiError("revision_conflict", 409, "The configuration backup changed.");
  }
  const currentContent = await readFile(service.manifestPath, "utf8").catch(() => {
    throw new ApiError("source_unavailable", 503, "The service configuration is unavailable.");
  });
  if (sha256(currentContent) !== stored.currentHash) {
    throw new ApiError("revision_conflict", 409, "The current service configuration changed.");
  }
  return { backupContent, currentContent };
}

function bindRestoreFacade(input: {
  service: DiscoveredService;
  workspaceRoot: string;
  servicesRoot: string;
  previewId: string;
  stored: StoredRestorePreview;
  actor: string;
}): McpGuardedActionFacade {
  const { service, workspaceRoot, servicesRoot, previewId, stored, actor } = input;
  const serviceId = service.manifest.id;
  const revision = `config-restore-${digest({
    context: stored.context,
    serviceId,
    revisionId: stored.revisionId,
    backupHash: stored.backupHash,
    currentHash: stored.currentHash,
  })}`;
  const stable = () => CONFIG_PREVIEW_ID_PATTERN.test(previewId)
    && stored.context === restoreContext({ workspaceRoot, servicesRoot, serviceRoot: service.serviceRoot })
    && Date.parse(stored.expiresAt) > Date.now();
  return {
    preflight: async () => {
      let executable = stable();
      if (executable) {
        try {
          await restoreRevisionContent(service, workspaceRoot, stored);
        } catch {
          executable = false;
        }
      }
      return {
        action: RESTORE_ACTION,
        targets: [serviceId],
        effects: [RESTORE_EFFECT],
        executable,
        skippedReason: executable ? null : "revision_conflict",
        revision,
        contextRevision: revision,
      };
    },
    execute: async (_action, parameters, approved) => {
      if (parameters.serviceId !== previewId || approved.revision !== revision) {
        throw new ApiError("binding_stale", 409, "The configuration restore preview is stale.");
      }
      if (!stable()) throw new ApiError("binding_stale", 409, "The configuration restore preview is stale.");
      const definitionRevision = await buildServiceMutationDefinitionRevision(service);
      if (definitionRevision !== stored.definitionRevision) {
        throw new ApiError("revision_conflict", 409, "The service definition revision changed.");
      }
      const { backupContent } = await restoreRevisionContent(service, workspaceRoot, stored);
      const saved = await saveServiceConfigDocument(service, workspaceRoot, {
        content: backupContent,
        actor,
        reason: `restore ${stored.revisionId}`,
      });
      await appendAuditEvent({
        serviceRoot: service.serviceRoot,
        source: "runtime-api",
        action: "service.config.save",
        actor,
        subject: "server.json",
        serviceId,
        method: "POST",
        routeTemplate: "/api/operator/v2/services/:serviceId/config/backups/:revisionId/restore/execute",
        outcome: "success",
        statusCode: 200,
        summary: "Restored service config document from backup.",
        reason: saved.backup.reason,
        relatedRevisionId: saved.backup.id,
        metadata: {
          configPath: saved.backup.path,
          previousHash: saved.backup.previousHash,
          currentHash: saved.backup.currentHash,
          validationStatus: saved.backup.validationStatus,
          restoredRevisionId: stored.revisionId,
        },
      });
      const state = getLifecycleState(serviceId);
      return {
        ok: true,
        status: "succeeded",
        targets: [serviceId],
        effects: [RESTORE_EFFECT],
        summary: "Restored service configuration from backup.",
        resultingState: [{ serviceId, installed: state.installed, configured: state.configured, running: state.running }],
      };
    },
  };
}

function configRestoreBody(value: unknown, executing: boolean): Record<string, string> {
  if (!value || typeof value !== "object" || Array.isArray(value)) {
    throw new ApiError("invalid_request", 400, "A configuration restore object is required.");
  }
  const body = value as Record<string, unknown>;
  const required = executing
    ? ["planId", "expectedRevision", "idempotencyKey", "confirmationId", "confirmationResponse"]
    : ["expectedRevision"];
  if (
    required.some((key) => typeof body[key] !== "string" || !body[key])
    || Object.entries(body).some(([key, entry]) => !required.includes(key)
      || typeof entry !== "string" || !entry || entry.length > 200)
  ) {
    throw new ApiError("invalid_request", 400, "Invalid configuration restore fields.");
  }
  return body as Record<string, string>;
}

export interface OperatorV2ConfigRestoreDependencies {
  service: DiscoveredService;
  workspaceRoot: string;
  servicesRoot: string;
  authorization: McpHttpAuthorization;
  operationService: McpOperationService;
  actor: string;
  revisionId: string;
  body: unknown;
  executing: boolean;
  enforceRestore: (confirmed: boolean) => void | Promise<void>;
}

export async function handleOperatorV2ConfigRestore(input: OperatorV2ConfigRestoreDependencies) {
  const { service, workspaceRoot, servicesRoot, authorization, operationService, actor, executing } = input;
  await input.enforceRestore(false);
  await assertMcpGuardedActionAuthorization({
    workspaceRoot,
    operatingMode: "guarded",
    authorization,
    action: RESTORE_ACTION,
  });
  const revisionId = requireRevisionId(input.revisionId);
  const body = configRestoreBody(input.body, executing);
  const requestFingerprint = operatorV2MutationRequestFingerprint(
    body,
    authorization,
    {
      workspaceRoot: path.resolve(workspaceRoot),
      servicesRoot: path.resolve(servicesRoot),
      serviceId: service.manifest.id,
    },
  );
  if (executing) {
    const existing = await operationService.findGuardedExecutionClaim({
      authorization,
      action: RESTORE_ACTION,
      requestFingerprint,
      guardedExecutionId: guardedActionExecutionId(
        authorization.actor.actorId,
        authorization.actor.clientId,
        body.idempotencyKey,
      ),
    });
    if (existing) return { kind: "accepted" as const, operation: buildOperatorV2Operation(existing.operation) };
  }
  if (!executing) {
    const definitionRevision = await buildServiceMutationDefinitionRevision(service);
    if (body.expectedRevision !== definitionRevision) {
      throw new ApiError("revision_conflict", 409, "The service definition revision is stale.");
    }
    const prepared = await prepareConfigRestorePreview(service, workspaceRoot, servicesRoot, revisionId);
    const facade = bindRestoreFacade({
      service,
      workspaceRoot,
      servicesRoot,
      previewId: prepared.previewId,
      stored: prepared.stored,
      actor,
    });
    const preview = await invokeMcpGuardedAction({
      workspaceRoot,
      operatingMode: "guarded",
      authorization,
      facade,
      action: RESTORE_ACTION,
      parameters: { serviceId: prepared.previewId, execute: false },
    });
    if (!preview.preflight.executable || !preview.confirmation.id || !preview.confirmation.confirmationPhrase) {
      throw new ApiError("revision_conflict", 409, "The configuration restore plan is stale.");
    }
    return {
      planId: preview.preflight.planId,
      expectedRevision: body.expectedRevision,
      revisionId,
      backupHash: prepared.stored.backupHash,
      currentHash: prepared.stored.currentHash,
      diffSummary: { added: prepared.diffSummary.added, removed: prepared.diffSummary.removed },
      confirmation: {
        required: true as const,
        id: preview.confirmation.id,
        phraseKey: preview.confirmation.confirmationPhrase,
      },
      expiresAt: preview.confirmation.expiresAt ?? prepared.stored.expiresAt,
    };
  }
  const binding = await readGuardedConfirmationPlan({
    workspaceRoot,
    authorization,
    action: RESTORE_ACTION,
    confirmationId: body.confirmationId,
    confirmationPhrase: body.confirmationResponse,
    planId: body.planId,
  });
  const previewId = binding.parameters.serviceId ?? "";
  if (!CONFIG_PREVIEW_ID_PATTERN.test(previewId)) {
    throw new ApiError("binding_stale", 409, "The configuration restore preview is unavailable.");
  }
  const stored = (await readPrivateJson(workspaceRoot, previewPath(workspaceRoot, previewId))) as unknown;
  if (!isStoredRestorePreview(stored)
    || stored.context !== restoreContext({ workspaceRoot, servicesRoot, serviceRoot: service.serviceRoot })
    || stored.serviceId !== service.manifest.id
    || stored.revisionId !== revisionId
    || stored.definitionRevision !== body.expectedRevision
    || Date.parse(stored.expiresAt) <= Date.now()) {
    throw new ApiError("binding_stale", 409, "The configuration restore preview is stale.");
  }
  await restoreRevisionContent(service, workspaceRoot, stored);
  const definitionRevision = await buildServiceMutationDefinitionRevision(service);
  if (definitionRevision !== stored.definitionRevision) {
    throw new ApiError("revision_conflict", 409, "The service definition revision changed.");
  }
  const facade = bindRestoreFacade({
    service,
    workspaceRoot,
    servicesRoot,
    previewId,
    stored,
    actor,
  });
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
    action: RESTORE_ACTION,
    parameters,
    hasDurableClaim: (guardedExecutionId) =>
      operationService.hasGuardedExecutionClaim({ authorization, guardedExecutionId }),
  });
  await input.enforceRestore(true);
  const submission = await operationService.submit({
    authorization,
    action: RESTORE_ACTION,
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
      action: RESTORE_ACTION,
      parameters,
      signal,
      reportProgress,
      correlationId,
    }),
  });
  if (submission.kind !== "accepted") {
    throw new ApiError("invalid_request", 400, "Durable configuration restore submission was not accepted.");
  }
  return { kind: "accepted" as const, operation: buildOperatorV2Operation(submission.payload.operation) };
}
