import type { DiscoveredService } from "../contracts/service.js";
import type { ServiceLifecycleState } from "../runtime/lifecycle/types.js";
import type { ServiceUpdateState } from "../runtime/updates/state.js";
import type { OperatorV2Availability } from "./operator-v2.js";

const readable = (): OperatorV2Availability => ({ supported: true, available: true, reasonCode: null });
const unsupported = (): OperatorV2Availability => ({ supported: false, available: false, reasonCode: "unsupported_capability" });
const scalarSelectors: Record<string, { type: string; constraints: Record<string, unknown> }> = {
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
export function buildOperatorV2ConfigForm(service: DiscoveredService, definitionRevision: string, modelEpoch: string) {
  const fields = Object.entries(scalarSelectors).map(([selector, declaration]) => {
    const value = selector.split(".").reduce<unknown>((parent, key) => parent && typeof parent === "object"
      ? (parent as Record<string, unknown>)[key] : undefined, service.manifest);
    return { selector, ...declaration, value: value ?? null, readonly: true, availability: readable() };
  });
  return { serviceId: service.manifest.id, definitionRevision, modelEpoch, fields, catalogs: [], availability: readable() };
}

export function buildOperatorV2SetupForm(service: DiscoveredService, definitionRevision: string, lifecycle: ServiceLifecycleState,
  availability: Record<string, OperatorV2Availability> = {}) {
  const steps = Object.entries(service.manifest.setup?.steps ?? {}).map(([stepId, step]) => {
    const grant = availability[stepId] ?? unsupported();
    return { stepId, description: step.description ?? stepId, rerun: step.rerun ?? "manual", definitionRevision,
      inputFields: [], status: lifecycle.setup.steps[stepId]?.status ?? null, availability: grant,
      expectedRevision: grant.available ? definitionRevision : null };
  });
  return { serviceId: service.manifest.id, definitionRevision, steps, availability: readable() };
}

export function buildOperatorV2ActionForm(service: DiscoveredService, definitionRevision: string) {
  const actions = Object.entries(service.manifest.actions ?? {}).map(([actionId, action]) => ({
    actionId, description: action.description ?? action.label ?? actionId, definitionRevision,
    payloadPolicy: { inline: false, references: false, allowMixed: false, required: false },
    inputFields: null, payloadReferences: [], requiredProfile: "operator", requiredScopes: [],
    declaredPermission: action.permissions?.[0] ?? "service:action", availability: unsupported(), expectedRevision: null,
  }));
  return { serviceId: service.manifest.id, definitionRevision, actions, availability: readable() };
}

export function buildOperatorV2UpdateForm(service: DiscoveredService, definitionRevision: string, state: ServiceUpdateState) {
  return { serviceId: service.manifest.id, definitionRevision, mode: service.manifest.updates?.mode ?? "disabled",
    runningService: service.manifest.updates?.runningService ?? "require-stopped", candidateId: null,
    checkStatus: state.lastCheck?.status ?? "not_checked", availability: unsupported(), expectedRevision: null };
}

export function buildOperatorV2RemovalForm(service: DiscoveredService, definitionRevision: string, generation: string) {
  return { serviceId: service.manifest.id, definitionRevision, generation,
    categories: ["runtime_artifacts", "config", "userdata", "backups", "logs", "private_recovery"].map(code => ({
      code, disposition: code === "runtime_artifacts" ? "unknown" : "retain",
    })), availability: unsupported(), expectedRevision: null };
}
