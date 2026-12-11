import { appendAuditEvent } from "../runtime/audit/store.js";
import { mutateOperatorActionItem, readOperatorActionQueue } from "../runtime/operator/action-queue.js";
import { mutateOperatorInboxItem, readOperatorInbox } from "../runtime/operator/inbox.js";
import { projectInbox, projectionRevision, projectionSnapshotBinding, projectionSource, projectQueue } from "./operator-v2-projections.js";
import { ApiError } from "./errors.js";

/**
 * operator/v2 inbox and queue review mutations (#2128).
 *
 * These are reversible operator-preference writes (read state, visibility,
 * acknowledgement, deferral), so they follow the service_meta_patch contract
 * rather than the guarded-plan contract: an explicit permission, a
 * compare-and-swap expectedRevision, a closed request schema, a redacted
 * projection response and an audit event. They carry no typed confirmation.
 *
 * expectedRevision is the sourceRevision of the projection page the client
 * read. Core recomputes that exact page (same route, query and actor binding)
 * from current state; any change since the read is a revision_conflict.
 * Repeating an identical request after success is therefore refused instead
 * of being applied twice.
 */

export const INBOX_REVIEW_CAPABILITIES = ["inbox_mark_read", "inbox_set_visibility"] as const;
const ROW_ID_PATTERN = /^[A-Za-z0-9][A-Za-z0-9._:@-]{0,127}$/u;
const ISO_PATTERN = /^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(?:\.\d{1,3})?Z$/u;
const MAX_DEFER_MS = 366 * 24 * 60 * 60 * 1000;

export interface ReviewBindingIdentity {
  workspace: string;
  services: string;
  instance: unknown;
  generation: unknown;
  actor: unknown;
}

export interface ParsedBinding extends ReviewBindingIdentity {
  route: string;
  query: Array<[string, string]>;
}

export function parseReviewBinding(raw: string | null): ParsedBinding | null {
  if (!raw) return null;
  try {
    const value = JSON.parse(raw) as ParsedBinding;
    return value && typeof value === "object" && typeof value.route === "string" && Array.isArray(value.query) ? value : null;
  } catch {
    return null;
  }
}

export function sameReviewIdentity(binding: ParsedBinding, identity: ReviewBindingIdentity): boolean {
  return JSON.stringify([binding.workspace, binding.services, binding.instance ?? null, binding.generation ?? null, binding.actor])
    === JSON.stringify([identity.workspace, identity.services, identity.instance ?? null, identity.generation ?? null, identity.actor]);
}

export function requireReviewRowId(raw: string): string {
  let rowId: string;
  try { rowId = decodeURIComponent(raw); } catch { throw new ApiError("not_found", 404, "The requested row is not available."); }
  if (!ROW_ID_PATTERN.test(rowId)) throw new ApiError("not_found", 404, "The requested row is not available.");
  return rowId;
}

export function requireReviewBody(value: unknown, keys: string[]): Record<string, unknown> {
  if (!value || typeof value !== "object" || Array.isArray(value)) throw new ApiError("invalid_request", 400, "A JSON object is required.");
  const body = value as Record<string, unknown>;
  if (Object.keys(body).some((key) => !keys.includes(key))) throw new ApiError("invalid_request", 400, "Unknown request fields.");
  if (typeof body.expectedRevision !== "string" || !/^projection-[a-f0-9]{64}$/u.test(body.expectedRevision)) {
    throw new ApiError("invalid_request", 400, "expectedRevision must be a projection sourceRevision.");
  }
  return body;
}

/** Resolve the page the client read and prove it is unchanged. */
export function boundReviewPage<T extends { rowId: string }>(input: {
  expectedRevision: string;
  route: string;
  identity: ReviewBindingIdentity;
  rowId: string;
  rowsFor: (query: URLSearchParams) => T[];
}): { binding: string; query: URLSearchParams; row: T } {
  const raw = projectionSnapshotBinding(input.expectedRevision);
  const binding = parseReviewBinding(raw);
  if (!raw || !binding || binding.route !== input.route || !sameReviewIdentity(binding, input.identity)) {
    throw new ApiError("revision_conflict", 409, "The page revision is stale; refresh and retry.");
  }
  const query = new URLSearchParams(binding.query);
  const rows = input.rowsFor(query);
  if (projectionRevision({ rows, binding: raw }) !== input.expectedRevision) {
    throw new ApiError("revision_conflict", 409, "The page changed since it was read; refresh and retry.");
  }
  const row = rows.find((candidate) => candidate.rowId === input.rowId);
  if (!row) throw new ApiError("not_found", 404, "The requested row is not available.");
  return { binding: raw, query, row };
}

export async function handleOperatorV2InboxPatch(input: {
  workspaceRoot: string;
  rawRowId: string;
  body: unknown;
  identity: ReviewBindingIdentity;
  actor: string;
}) {
  const rowId = requireReviewRowId(input.rawRowId);
  const body = requireReviewBody(input.body, ["expectedRevision", "op", "visibility"]);
  let mutation: "read" | "hide" | "unhide";
  if (body.op === "mark_read") {
    if ("visibility" in body) throw new ApiError("invalid_request", 400, "mark_read does not accept visibility.");
    mutation = "read";
  } else if (body.op === "set_visibility") {
    if (body.visibility !== "visible" && body.visibility !== "hidden") throw new ApiError("invalid_request", 400, "visibility must be visible or hidden.");
    mutation = body.visibility === "hidden" ? "hide" : "unhide";
  } else {
    throw new ApiError("invalid_request", 400, "op must be mark_read or set_visibility.");
  }
  const route = "/api/operator/v2/inbox";
  const items = (await projectionSource(readOperatorInbox(input.workspaceRoot, { strict: true }))).items;
  const rowsFor = (source: typeof items) => (query: URLSearchParams) => projectInbox(source, query, INBOX_REVIEW_CAPABILITIES);
  const bound = boundReviewPage({ expectedRevision: body.expectedRevision as string, route, identity: input.identity, rowId, rowsFor: rowsFor(items) });
  const auditBase = {
    workspaceRoot: input.workspaceRoot,
    source: "operator" as const,
    action: `operator.inbox.${body.op as string}`,
    actor: input.actor,
    subject: rowId,
    ...(bound.row.serviceId !== "@runtime" ? { serviceId: bound.row.serviceId } : {}),
    method: "PATCH",
    routeTemplate: "/api/operator/v2/inbox/:rowId",
  };
  let updated;
  try {
    updated = (await mutateOperatorInboxItem(input.workspaceRoot, rowId, mutation)).items;
  } catch {
    await appendAuditEvent({ ...auditBase, outcome: "failure", statusCode: 503, summary: "Operator inbox review update failed." });
    throw new ApiError("storage_unavailable", 503, "The inbox could not be updated.");
  }
  await appendAuditEvent({ ...auditBase, outcome: "success", statusCode: 200, summary: "Updated an operator inbox row through operator/v2.",
    metadata: { op: body.op as string, visibility: typeof body.visibility === "string" ? body.visibility : null } });
  const item = updated.find((candidate) => candidate.id === rowId);
  if (!item) throw new ApiError("source_unavailable", 503, "The inbox row readback is unavailable.");
  const rows = rowsFor(updated)(bound.query);
  return {
    rowId,
    sourceRevision: projectionRevision({ rows, binding: bound.binding }),
    status: item.state,
    visibility: item.visibility,
  };
}

export async function handleOperatorV2QueueMutation(input: {
  workspaceRoot: string;
  rawRowId: string;
  mutation: "acknowledge" | "defer";
  body: unknown;
  identity: ReviewBindingIdentity;
  actor: string;
  now?: () => number;
}) {
  const rowId = requireReviewRowId(input.rawRowId);
  const body = requireReviewBody(input.body, input.mutation === "defer" ? ["expectedRevision", "deferredUntil"] : ["expectedRevision"]);
  let deferredUntil: string | null = null;
  if (input.mutation === "defer") {
    const now = (input.now ?? Date.now)();
    const until = typeof body.deferredUntil === "string" && ISO_PATTERN.test(body.deferredUntil) ? Date.parse(body.deferredUntil) : Number.NaN;
    if (!Number.isFinite(until) || until <= now || until - now > MAX_DEFER_MS) {
      throw new ApiError("validation_failed", 422, "deferredUntil must be a future UTC time within one year.");
    }
    deferredUntil = new Date(until).toISOString();
  }
  const route = "/api/operator/v2/queue";
  const items = (await projectionSource(readOperatorActionQueue(input.workspaceRoot, { strict: true }))).items;
  const rowsFor = (source: typeof items) => (query: URLSearchParams) => projectQueue(source, query);
  const bound = boundReviewPage({ expectedRevision: body.expectedRevision as string, route, identity: input.identity, rowId, rowsFor: rowsFor(items) });
  const auditBase = {
    workspaceRoot: input.workspaceRoot,
    source: "operator" as const,
    action: `operator.action.${input.mutation}`,
    actor: input.actor,
    subject: rowId,
    ...(bound.row.serviceId !== "@runtime" ? { serviceId: bound.row.serviceId } : {}),
    method: "POST",
    routeTemplate: `/api/operator/v2/queue/:rowId/${input.mutation}`,
  };
  let updated;
  try {
    updated = (await mutateOperatorActionItem(input.workspaceRoot, rowId, input.mutation, {
      actor: input.actor,
      reason: "operator/v2",
      ...(deferredUntil ? { deferredUntil } : {}),
    })).items;
  } catch {
    await appendAuditEvent({ ...auditBase, outcome: "failure", statusCode: 503, summary: "Operator queue review update failed." });
    throw new ApiError("storage_unavailable", 503, "The queue could not be updated.");
  }
  await appendAuditEvent({ ...auditBase, outcome: "success", statusCode: 200, summary: `Operator queue ${input.mutation} completed through operator/v2.`,
    metadata: { deferredUntil } });
  const item = updated.find((candidate) => candidate.id === rowId);
  if (!item) throw new ApiError("source_unavailable", 503, "The queue row readback is unavailable.");
  const rows = rowsFor(updated)(bound.query);
  return { rowId, sourceRevision: projectionRevision({ rows, binding: bound.binding }), status: item.status };
}
