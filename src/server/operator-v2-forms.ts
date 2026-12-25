import { constants } from "node:fs";
import { lstat, open, readFile } from "node:fs/promises";
import { ApiError } from "./errors.js";
import { getServiceStatePaths } from "../runtime/state/paths.js";
import { createEmptyServiceUpdateState } from "../runtime/updates/state.js";
import type { DiscoveredService } from "../contracts/service.js";
import type { ServiceLifecycleState } from "../runtime/lifecycle/types.js";
import type { ServiceUpdateState } from "../runtime/updates/state.js";
import type { OperatorV2Availability } from "./operator-v2.js";

const readable = (): OperatorV2Availability => ({ supported: true, available: true, reasonCode: null });
const unsupported = (): OperatorV2Availability => ({ supported: false, available: false, reasonCode: "unsupported_capability" });
function boundedEntries<T>(declarations: Record<string, T> | undefined): Array<[string, T]> {
  const entries = Object.entries(declarations ?? {});
  if (entries.length > 128) throw new ApiError("limit_exceeded", 400, "The form declaration count exceeds the operator limit.");
  return entries;
}

function description(value: string): string {
  if (Buffer.byteLength(value, "utf8") > 1024 || /[\p{Cc}\u2028\u2029]/u.test(value)) {
    throw new ApiError("source_corrupt", 503, "The form description is outside the public contract.");
  }
  return value;
}

export const operatorV2ConfigScalarSelectors: Record<string, { type: string; constraints: Record<string, unknown> }> = {
  enabled: { type: "boolean", constraints: {} },
  autostart: { type: "boolean", constraints: {} },
  serviceorder: { type: "integer", constraints: { minimum: Number.MIN_SAFE_INTEGER, maximum: Number.MAX_SAFE_INTEGER } },
  "monitoring.enabled": { type: "boolean", constraints: {} },
  "monitoring.intervalSeconds": { type: "integer", constraints: { minimum: 1, maximum: Number.MAX_SAFE_INTEGER } },
  "monitoring.unhealthyThreshold": { type: "integer", constraints: { minimum: 1, maximum: Number.MAX_SAFE_INTEGER } },
  "monitoring.startupGraceSeconds": { type: "integer", constraints: { minimum: 0, maximum: Number.MAX_SAFE_INTEGER } },
  "restartPolicy.enabled": { type: "boolean", constraints: {} },
  "restartPolicy.onCrash": { type: "boolean", constraints: {} },
  "restartPolicy.onUnhealthy": { type: "boolean", constraints: {} },
  "restartPolicy.maxAttempts": { type: "integer", constraints: { minimum: 0, maximum: Number.MAX_SAFE_INTEGER } },
  "restartPolicy.backoffSeconds": { type: "integer", constraints: { minimum: 0, maximum: Number.MAX_SAFE_INTEGER } },
  "updates.enabled": { type: "boolean", constraints: {} },
  "updates.mode": { type: "enum", constraints: { values: ["disabled", "notify", "download", "install"] } },
  "updates.track": { type: "string", constraints: { maxBytes: 4096 } },
  "updates.checkIntervalSeconds": { type: "integer", constraints: { minimum: 60, maximum: Number.MAX_SAFE_INTEGER } },
  "updates.runningService": { type: "enum", constraints: { values: ["skip", "require-stopped", "stop-start", "restart"] } },
  "files.enabled": { type: "boolean", constraints: {} },
};

// No environment, command, path, secret or arbitrary manifest subtree is public.
// `editable` is granted only when the caller passed the guarded config_patch
// authorization (#2128); otherwise every field stays a readonly projection.
export function buildOperatorV2ConfigForm(service: DiscoveredService, definitionRevision: string, modelEpoch: string, editable = false) {
  const fields = Object.entries(operatorV2ConfigScalarSelectors).map(([selector, declaration]) => {
    const value = selector.split(".").reduce<unknown>((parent, key) => parent && typeof parent === "object"
      ? (parent as Record<string, unknown>)[key] : undefined, service.manifest);
    return { selector, ...declaration, value: value ?? null, readonly: !editable, availability: readable() };
  });
  return { serviceId: service.manifest.id, definitionRevision, modelEpoch, fields, catalogs: [], availability: readable() };
}

export function buildOperatorV2SetupForm(service: DiscoveredService, definitionRevision: string, lifecycle: ServiceLifecycleState,
  availability: Record<string, OperatorV2Availability> = {}) {
  const steps = boundedEntries(service.manifest.setup?.steps).map(([stepId, step]) => {
    const grant = availability[stepId] ?? unsupported();
    return { stepId, description: description(step.description ?? stepId), rerun: step.rerun ?? "manual", definitionRevision,
      inputFields: [], status: lifecycle.setup.steps[stepId]?.status ?? null, availability: grant,
      expectedRevision: grant.available ? definitionRevision : null };
  });
  return { serviceId: service.manifest.id, definitionRevision, steps, availability: readable() };
}

// Declared actions are runnable through operator/v2 (#2128) only when the caller
// supplies a per-action grant from the guarded declared_action_run preflight.
// Inline or referenced payloads are not served on v2 yet, so actions that require
// a payload stay unsupported.
export function buildOperatorV2ActionForm(service: DiscoveredService, definitionRevision: string,
  grants: Record<string, OperatorV2Availability> = {}) {
  const actions = boundedEntries(service.manifest.actions).map(([actionId, action]) => {
    const grant = grants[actionId] ?? unsupported();
    return {
      actionId, description: description(action.description ?? action.label ?? actionId), definitionRevision,
      payloadPolicy: { inline: false, references: false, allowMixed: false, required: false },
      inputFields: null, payloadReferences: [], requiredProfile: "operator",
      requiredScopes: grant.supported ? ["service-lasso:lifecycle:write"] : [],
      declaredPermission: action.permissions?.[0] ?? "service:read", availability: grant,
      expectedRevision: grant.available ? definitionRevision : null,
    };
  });
  return { serviceId: service.manifest.id, definitionRevision, actions, availability: readable() };
}

/** Exact public release tag, restricted to the intersection of the existing Go/Rust ID grammar. */
export function operatorV2UpdateCandidateId(state: ServiceUpdateState): string | null {
  const tag = state.downloadedCandidate?.tag;
  return typeof tag === "string" && Buffer.byteLength(tag, "utf8") > 0 && Buffer.byteLength(tag, "utf8") <= 128 &&
    Buffer.from(tag, "utf8").toString("utf8") === tag && !/[\p{Cc}\u2028-\u202e\u2066-\u2069]/u.test(tag) ? tag : null;
}

export function buildOperatorV2UpdateForm(service: DiscoveredService, definitionRevision: string, state: ServiceUpdateState,
  grant?: { availability: OperatorV2Availability; expectedRevision: string | null }) {
  const availability = grant?.availability ?? unsupported();
  return { serviceId: service.manifest.id, definitionRevision, mode: service.manifest.updates?.mode ?? "disabled",
    runningService: service.manifest.updates?.runningService ?? "require-stopped",
    candidateId: availability.available ? operatorV2UpdateCandidateId(state) : null,
    checkStatus: state.lastCheck?.status ?? "not_checked", availability,
    expectedRevision: availability.available ? grant?.expectedRevision ?? null : null };
}

function operatorV2RemovalCategories(available: boolean) {
  return ["runtime_artifacts", "config", "userdata", "backups", "logs", "private_recovery"].map(code => ({
    code, disposition: code === "runtime_artifacts" ? available ? "eligible_remove" : "unknown" : "retain",
  }));
}

export function buildOperatorV2RemovalForm(service: DiscoveredService, definitionRevision: string, generation: string,
  expectedRevision: string | null, availability: OperatorV2Availability) {
  return { serviceId: service.manifest.id, definitionRevision, generation,
    categories: operatorV2RemovalCategories(availability.available), availability, expectedRevision };
}

// The legacy reader normalizes unavailable state to an empty record. The typed
// form must preserve that distinction and may say not_checked only for absence.
export async function readOperatorV2UpdateState(service: DiscoveredService): Promise<ServiceUpdateState> {
  let raw: string;
  try { raw = await readFile(getServiceStatePaths(service.serviceRoot).updates, "utf8"); }
  catch (error) {
    if ((error as NodeJS.ErrnoException).code === "ENOENT") return createEmptyServiceUpdateState(service.manifest.id);
    throw new ApiError("source_unavailable", 503, "Update state is unavailable.");
  }
  return parseUpdateState(service, raw);
}

function parseUpdateState(service: DiscoveredService, raw: string): ServiceUpdateState {
  let state: ServiceUpdateState;
  try { state = JSON.parse(raw) as ServiceUpdateState; }
  catch { throw new ApiError("source_corrupt", 503, "Update state is invalid."); }
  if (!state || typeof state !== "object" || Array.isArray(state) || state.serviceId !== service.manifest.id ||
      !("lastCheck" in state) || state.lastCheck !== null &&
      (!state.lastCheck || typeof state.lastCheck !== "object" ||
       !["latest", "update_available", "pinned", "unavailable", "check_failed"].includes(state.lastCheck.status))) {
    throw new ApiError("source_corrupt", 503, "Update state is invalid.");
  }
  return state;
}

/** Frequent inventory reads must not block on special files or load unbounded hook output. */
export async function observeOperatorUpdateStatus(service: DiscoveredService) {
  const file = getServiceStatePaths(service.serviceRoot).updates;
  try {
    const before = await lstat(file);
    if (!before.isFile() || before.size > 1024 * 1024) return "unknown" as const;
    const handle = await open(file, constants.O_RDONLY | (constants.O_NOFOLLOW ?? 0) | (constants.O_NONBLOCK ?? 0));
    try {
      const stat = await handle.stat();
      if (!stat.isFile() || stat.ino !== before.ino || stat.dev !== before.dev || stat.size !== before.size) {
        return "unknown" as const;
      }
      const bytes = Buffer.alloc(stat.size);
      if ((await handle.read(bytes)).bytesRead !== stat.size) return "unknown" as const;
      return parseUpdateState(service, bytes.toString("utf8")).lastCheck?.status ?? ("not_checked" as const);
    } finally {
      await handle.close();
    }
  } catch (error) {
    return (error as NodeJS.ErrnoException).code === "ENOENT" ? "not_checked" as const : "unknown" as const;
  }
}
