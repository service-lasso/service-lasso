import type { ServiceLifecycleState } from "../runtime/lifecycle/types.js";
import { listServiceActionRuns } from "../runtime/actions/runs.js";
import { readServiceRecoveryHistory } from "../runtime/recovery/history.js";
import { readOperatorV2UpdateState } from "./operator-v2-forms.js";
import { createHash } from "node:crypto";
import type { DiscoveredService } from "../contracts/service.js";
import type { AuditEvent } from "../contracts/api.js";
import type { OperatorInboxItem } from "../runtime/operator/inbox.js";
import type { OperatorActionItem } from "../runtime/operator/action-queue.js";
import type { McpOperationPublicRecord } from "../runtime/operator/mcp-operations.js";
import type { DependencyGraph } from "../runtime/manager/DependencyGraph.js";
import type { ServiceHealthHistoryState } from "../runtime/health/history.js";
import type { ServiceVariablesPayload } from "../runtime/operator/variables.js";
import type { ServiceNetworkPayload } from "../runtime/operator/network.js";
import { redactDiagnosticsValue } from "../runtime/diagnostics/bundle.js";
import { ApiError } from "./errors.js";
import { queueRowPlanId } from "./operator-v2-queue-plan-id.js";
import type { OperatorV2Page } from "./operator-v2.js";

export async function projectionSource<T>(read: Promise<T>): Promise<T> {
  try { return await read; }
  catch (error) { if (error instanceof ApiError) throw error; throw new ApiError("source_unavailable", 503, "Projection source is unavailable."); }
}
export const projectionAvailable = { supported: true, available: true, reasonCode: null };
const unavailable = { supported: true, available: false, reasonCode: "dependency_blocked" };
// Summary fields come from metadata stores, never details, evidence, payloads or commands.
export function publicProjectionText(value: string, max = 512): string {
  const safe = String(redactDiagnosticsValue(value)).replace(/[\u0000-\u001f\u007f-\u009f]/g, " ")
    .replace(/(?:[A-Za-z]:[\\/]|\/)[^\s,;]+/g, "[path]")
    .replace(/(?:bearer\s+\S+|(?:password|secret|token|credential|cookie|private[_-]?key)\s*[:=]\s*[^\s,;]+|(?:gh[pousr]_|xox[baprs]-)\S+)/gi, "[masked]")
    ;
  let result = "";
  for (const character of safe) { if (Buffer.byteLength(result + character) > max) break; result += character; }
  return result;
}
export function projectionRevision(value: unknown): string {
  return "projection-" + createHash("sha256").update(JSON.stringify(value)).digest("hex");
}

const projectionSnapshots = new Map<string, { rows: unknown[]; binding: string; expires: number }>();
/**
 * Live (unexpired) binding for a page sourceRevision issued by projectionPage.
 * Review mutations (#2128) use it to recompute the exact page the client read
 * and compare-and-swap against its sourceRevision.
 */
export function projectionSnapshotBinding(revision: string): string | null {
  const entry = projectionSnapshots.get(revision);
  if (!entry || entry.expires < Date.now()) return null;
  return entry.binding;
}
export function validateProjectionQuery(query: URLSearchParams, allowed: string[] = []): void {
  for (const key of query.keys()) if (!["limit", "cursor", ...allowed].includes(key) || query.getAll(key).length !== 1) throw new ApiError("invalid_request", 400, "Invalid projection query.");
}
export function projectionPage<T>(rows: T[], query: URLSearchParams, binding: string, defaultLimit = 25): OperatorV2Page<T> {
  const limit = Number(query.get("limit") ?? defaultLimit);
  if (!Number.isSafeInteger(limit) || limit < 1 || limit > defaultLimit) throw new ApiError("invalid_request", 400, "Invalid page size.");
  const now = Date.now();
  for (const [key, entry] of projectionSnapshots) if (entry.expires < now) projectionSnapshots.delete(key);
  let revision = projectionRevision({ rows, binding });
  let offset = 0;
  let expires = now + 60_000;
  const cursor = query.get("cursor");
  if (cursor) {
    const match = /^([a-f0-9]{64}):(\d+):(\d+)$/.exec(cursor);
    if (!match) throw new ApiError("invalid_request", 400, "Invalid cursor.");
    revision = "projection-" + match[1];
    const snapshot = projectionSnapshots.get(revision);
    if (!snapshot || snapshot.binding !== binding || Number(match[3]) !== snapshot.expires) throw new ApiError("binding_stale", 409, "The snapshot expired; refresh the page.");
    rows = snapshot.rows as T[];
    expires = snapshot.expires;
    offset = Number(match[2]);
    if (!Number.isSafeInteger(offset) || offset > rows.length) throw new ApiError("invalid_request", 400, "Invalid cursor.");
  } else {
    const previous = projectionSnapshots.get(revision);
    if (previous) expires = previous.expires;
    else {
      if (projectionSnapshots.size >= 128) projectionSnapshots.delete(projectionSnapshots.keys().next().value!);
      projectionSnapshots.set(revision, { rows, binding, expires });
    }
  }
  return { snapshotId: revision, sourceRevision: revision, rows: rows.slice(offset, offset + limit),
    nextCursor: offset + limit < rows.length ? `${revision.slice(11)}:${offset + limit}:${expires}` : null,
    expiresAt: new Date(expires).toISOString(), truncated: false };
}
export function projectionFilter(query: URLSearchParams, key: string, allowed: string[], fallback = "all"): string {
  const value = query.get(key) ?? fallback;
  if (!allowed.includes(value)) throw new ApiError("invalid_request", 400, "Invalid projection filter.");
  return value;
}
export function projectGraph(services: DiscoveredService[], graph: DependencyGraph) {
  const byId = new Map(services.map(service => [service.manifest.id, service]));
  const edges = services.flatMap(service => {
    let dependencies;
    try { dependencies = graph.getServiceDependencies(service.manifest.id); }
    catch { throw new ApiError("source_unavailable", 503, "Dependency resolution is unavailable."); }
    const providers = new Set(dependencies.providerRequirements.map(item => item.serviceId));
    return dependencies.dependencies.flatMap(from => {
      const kinds = [...(service.manifest.depend_on?.includes(from) ? ["service"] : []), ...(providers.has(from) ? ["provider"] : [])];
      return kinds.map(kind => ({ fromServiceId: from, toServiceId: service.manifest.id, kind, state: byId.has(from) ? "satisfied" : "blocked" }));
    });
  });
  const ids = [...new Set([...byId.keys(), ...edges.map(edge => edge.fromServiceId)])].sort();
  return ids.flatMap(serviceId => {
    const service = byId.get(serviceId);
    const incoming = edges.filter(edge => edge.toServiceId === serviceId).sort((a,b) => Buffer.compare(Buffer.from(a.fromServiceId), Buffer.from(b.fromServiceId)) || Buffer.compare(Buffer.from(a.kind), Buffer.from(b.kind)));
    const node = { serviceId, role: service ? service.manifest.role === "provider" ? "provider" : "service" : "unknown", presence: service ? "present" : "missing", availability: service ? projectionAvailable : unavailable };
    const groups = [];
    for (let offset = 0; offset < Math.max(1, incoming.length); offset += 16) groups.push({ node, edges: incoming.slice(offset, offset + 16), edgeOffset: offset, edgeTotal: incoming.length, complete: offset + 16 >= incoming.length });
    return groups;
  });
}
export function projectVariables(payload: ServiceVariablesPayload, query: URLSearchParams) {
  const scope = projectionFilter(query, "scope", ["all", "manifest", "global", "runtime", "derived"]);
  return payload.variables.map(item => ({ name: publicProjectionText(item.key, 128), scope: item.scope === "broker" ? "runtime" : item.scope,
    resolution: item.scope === "broker" || /secret|password|passwd|token|credential|cookie|private.?key/i.test(item.key) || /\$\{?(?:broker|secret)|secret-ref|broker:/i.test(item.value) ? "masked" : item.value && !/\$\{/.test(item.value) ? "set" : "unset" }))
    .filter(item => scope === "all" || item.scope === scope);
}
export function projectEndpoints(payload: ServiceNetworkPayload, running: boolean, boundPorts: Record<string, number>) {
  return payload.endpoints.flatMap(item => {
    let protocol = item.protocol ?? item.transport;
    let port = item.port;
    if (item.url) { try { const url = new URL(item.url); protocol ??= url.protocol.slice(0,-1); port ??= url.port ? Number(url.port) : protocol === "https" ? 443 : protocol === "http" ? 80 : undefined; } catch { /* unresolved URL */ } }
    if (!protocol || !["http", "https", "tcp", "udp"].includes(protocol)) return [];
    const validPort = port && Number.isInteger(port) && port > 0 && port <= 65535 ? port : null;
    const allocationId = item.kind === "network" ? item.id : item.target;
    const network = allocationId ? payload.endpoints.find(endpoint => endpoint.id === allocationId && endpoint.kind === "network") : undefined;
    const allocated = running && validPort !== null && network !== undefined && boundPorts[allocationId!] === validPort;
    return [{ label: publicProjectionText(item.label, 256), protocol, port: validPort, availability: allocated ? projectionAvailable : unavailable }];
  });
}
export function projectHealth(state: ServiceHealthHistoryState, query: URLSearchParams) {
  const status = projectionFilter(query, "status", ["all", "healthy", "unhealthy"]);
  return state.transitions.slice(-50).map((item,index) => ({ rowId: "health-" + projectionRevision({ item, index }).slice(11), serviceId: state.serviceId, kind: "health", status: item.status, phase: "observed", outcome: item.status, startedAt: item.at, endedAt: item.at, summary: `Health ${item.status}` }))
    .filter(item => status === "all" || item.status === status).sort((a,b) => b.startedAt.localeCompare(a.startedAt));
}
export function projectInbox(items: OperatorInboxItem[], query: URLSearchParams, capabilityIds: readonly string[] = []) {
  const filter = projectionFilter(query, "filter", ["all","unread","updates","system","workflow","service","errors","hidden"]);
  return items.filter(item => (filter === "hidden" ? item.visibility === "hidden" : item.visibility === "visible") &&
    (filter === "all" || filter === "hidden" || filter === "unread" && item.state === "unread" || filter === "updates" && item.type === "update" || filter === "errors" && ["error","critical"].includes(item.severity) || item.type === filter))
    .filter(item => !query.get("serviceId") || item.relatedTarget?.serviceId === query.get("serviceId"))
    .map(item => ({ rowId: item.id, serviceId: item.relatedTarget?.serviceId ?? "@runtime", kind: item.type, source: item.source, severity: item.severity, status: item.state, visibility: item.visibility, createdAt: item.createdAt, summary: publicProjectionText(item.summary), capabilityIds: [...capabilityIds] }))
    .sort((a,b) => b.createdAt.localeCompare(a.createdAt) || a.rowId.localeCompare(b.rowId));
}
export function projectQueue(items: OperatorActionItem[], query: URLSearchParams) {
  const status = projectionFilter(query, "status", ["all","open","acknowledged","deferred"], "open");
  return items.filter(item => (status === "all" || item.status === status) && (!query.get("serviceId") || item.source.serviceId === query.get("serviceId")))
    .map(item => ({ rowId: item.id, serviceId: item.source.serviceId ?? "@runtime", kind: item.source.kind, status: item.status, severity: item.severity, createdAt: item.createdAt, summary: publicProjectionText(item.summary), planId: queueRowPlanId(item) }))
    .sort((a,b) => b.createdAt.localeCompare(a.createdAt) || a.rowId.localeCompare(b.rowId));
}
export function projectAudit(events: AuditEvent[], query: URLSearchParams) {
  const status = projectionFilter(query, "status", ["all","success","failure","denied","skipped"]);
  return events.filter(item => (status === "all" || item.outcome === status) && (!query.get("action") || item.action === query.get("action")))
    .flatMap(item => {
      const targets = item.serviceId ? [item.serviceId] : Array.isArray(item.metadata?.targetIds)
        ? item.metadata.targetIds.filter((id): id is string => typeof id === "string" && /^@?[A-Za-z0-9][A-Za-z0-9._-]{0,127}$/.test(id)) : [];
      return [...new Set(targets.length ? targets : ["@runtime"])].filter(serviceId => !query.get("serviceId") || serviceId === query.get("serviceId"))
        .map(serviceId => ({ rowId: item.serviceId || !targets.length ? item.id : "audit-" + projectionRevision({ id: item.id, serviceId }).slice(11), serviceId, actor: publicProjectionText(item.actor, 128), action: publicProjectionText(item.action, 128), status: item.outcome, time: item.timestamp, summary: publicProjectionText(item.summary), integrity: item.chainStatus === "verified" ? "verified" : item.chainStatus === "broken" ? "failed" : "unverified" }));
    });
}
export interface ProjectionHistoryRow { rowId: string; serviceId: string; kind: string; status: string; phase: string; outcome: string | null; startedAt: string; endedAt: string | null; summary: string }
function operationHistoryKind(action: string): string {
  return action.startsWith("update_") ? "update" : action === "setup_step_run" ? "setup" : action === "declared_action_run" ? "action" : "lifecycle";
}
export function projectOperations(operations: McpOperationPublicRecord[], serviceId: string): ProjectionHistoryRow[] {
  return operations.filter(operation => operation.targetIds.includes(serviceId)).flatMap(item => {
    const kind = operationHistoryKind(item.action);
    // Setup/action history records outcomes; active work remains in operation readback.
    if (["setup", "action"].includes(kind) && item.outcome === null) return [];
    if (["setup", "action"].includes(kind) && !["succeeded", "failed", "skipped"].includes(item.status)) throw new ApiError("source_unavailable", 503, "The operation outcome cannot be represented in this history.");
    return [{ rowId: item.operationId, serviceId, kind, status: item.status,
      phase: ["setup", "action"].includes(kind) ? item.status === "succeeded" ? "completed" : item.status : item.phase,
      outcome: item.outcome, startedAt: item.createdAt, endedAt: item.completedAt, summary: publicProjectionText(item.summary) }];
  });
}

export async function readProjectionHistory(service: DiscoveredService, lifecycle: ServiceLifecycleState, operations: McpOperationPublicRecord[], kind: string): Promise<ProjectionHistoryRow[]> {
  const serviceId = service.manifest.id;
  const history = projectOperations(operations.filter(operation => kind === "all" || operationHistoryKind(operation.action) === kind), serviceId);
  const terminal = (id: string, rowKind: string, status: string, start: string, end: string) => ({ rowId: id, serviceId, kind: rowKind, status, phase: status === "succeeded" ? "completed" : status, outcome: status, startedAt: start, endedAt: end, summary: `${rowKind} ${status}` });
  if (kind === "all" || kind === "setup") for (const step of Object.values(lifecycle.setup.steps)) for (const run of step.history) history.push(terminal(run.runId, "setup", run.status, run.startedAt, run.finishedAt));
  if (kind === "all" || kind === "action") for (const run of await listServiceActionRuns(service)) history.push(terminal(run.runId, "action", run.status, run.startedAt, run.finishedAt));
  if (kind === "all" || kind === "update") {
    const update = await readOperatorV2UpdateState(service);
    if (update.lastCheck) history.push({ rowId: `update-${Date.parse(update.lastCheck.checkedAt)}`, serviceId, kind: "update", status: update.lastCheck.status, phase: "checked", outcome: update.lastCheck.status, startedAt: update.lastCheck.checkedAt, endedAt: update.lastCheck.checkedAt, summary: `Update ${update.lastCheck.status}` });
  }
  if (kind === "all" || kind === "lifecycle") {
    for (const trace of [...lifecycle.runtime.startTrace.history, ...(lifecycle.runtime.startTrace.current ? [lifecycle.runtime.startTrace.current] : [])].filter((trace, index, all) => all.findIndex(other => other.attemptId === trace.attemptId) === index)) history.push({ rowId: trace.attemptId, serviceId, kind: "lifecycle", status: trace.status === "blocked" ? "failed" : trace.status, phase: trace.status === "succeeded" ? "completed" : trace.status === "running" ? "executing" : "failed", outcome: trace.status === "running" ? null : trace.status === "succeeded" ? "succeeded" : "failed", startedAt: trace.startedAt, endedAt: trace.finishedAt, summary: `Lifecycle ${trace.action} ${trace.status}` });
    const recovery = await readServiceRecoveryHistory(service);
    for (const event of recovery.events) {
      if (event.kind !== "restart") continue;
      history.push(terminal(`recovery-${Date.parse(event.at)}`, "lifecycle", event.ok ? "succeeded" : "failed", event.at, event.at));
    }
  }
  return history.sort((a,b) => b.startedAt.localeCompare(a.startedAt) || a.rowId.localeCompare(b.rowId));
}
