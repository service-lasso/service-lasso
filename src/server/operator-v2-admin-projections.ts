import type { DiscoveredService } from "../contracts/service.js";
import { builtInAccessGroupTemplates, serviceLassoPermissionCatalogue } from "../platform/security-model.js";
import type { RuntimeAuthPolicyStatus } from "../runtime/auth/request-policy.js";
import type { ServiceLifecycleState } from "../runtime/lifecycle/types.js";
import { isSafeRouteMetadataText, type EffectiveServiceRouteMetadataSummary } from "../runtime/operator/endpoints.js";
import type { getServiceLassoMcpCapabilities } from "../runtime/operator/mcp.js";
import type { McpOperatingMode } from "../runtime/operator/mcp-auth.js";
import type { ServiceNetworkPayload } from "../runtime/operator/network.js";
import { actorHasPermission, permissionActorFromRuntimeAuth } from "../runtime/permissions/enforcement.js";
import { ApiError } from "./errors.js";
import { publicProjectionText } from "./operator-v2-projections.js";

function unavailable(): never {
  throw new ApiError("source_unavailable", 503, "The projection source is unavailable.");
}

function member<T extends string>(value: string | undefined, allowed: readonly T[]): T {
  if (value === undefined || !allowed.includes(value as T)) unavailable();
  return value as T;
}

function identifier(value: string, maxBytes = 128): string {
  if (Buffer.byteLength(value) > maxBytes || !/^@?[A-Za-z0-9][A-Za-z0-9._-]*$/.test(value)) unavailable();
  return value;
}

function port(value: number | undefined): number | null {
  if (value === undefined || value === 0) return null;
  if (!Number.isInteger(value) || value < 1 || value > 65535) unavailable();
  return value;
}

const protocols = ["http", "https", "tcp", "udp"] as const;
const endpointKinds = ["network", "url", "mount", "device", "health"] as const;
const endpointSources = ["manifest.endpoints", "manifest.ports", "manifest.urls", "manifest.portmapping", "healthcheck"] as const;
const exposures = ["local", "lan", "public"] as const;

function endpointIdentifier(value: string, ordinal: number, maxBytes = 128): string {
  if (Buffer.byteLength(value) <= maxBytes && isSafeRouteMetadataText(value) && /^[A-Za-z0-9][A-Za-z0-9._:-]*$/.test(value)) return value;
  return `~${ordinal}`;
}

function protocol(value: string | undefined) {
  return protocols.find(candidate => candidate === value) ?? null;
}

export function projectAdminSecurity(auth: RuntimeAuthPolicyStatus) {
  const actor = permissionActorFromRuntimeAuth(auth);
  const permissions = serviceLassoPermissionCatalogue.filter(entry => actorHasPermission(actor, entry.key)).map(entry => entry.key);
  return [
    { kind: "policy", rowId: "runtime-policy", remoteAuthRequired: auth.policy.remoteAuthRequired,
      trustProxyHeaders: auth.policy.trustProxyHeaders, ssoEnabled: auth.policy.zitadelEnabled,
      localTokenConfigured: auth.policy.localTokenConfigured, localOperatorConfigured: auth.policy.localOperatorConfigured,
      forceSso: auth.policy.forceSso, firstRunPending: auth.policy.firstRunPending,
      credentialsAcknowledged: auth.policy.credentialsAcknowledged },
    { kind: "current_actor", rowId: "current-actor", actorKind: member(auth.actor.kind ?? undefined, ["local-root", "local-token", "zitadel"]), permissions },
    ...builtInAccessGroupTemplates.map(group => ({ kind: "group", rowId: `group-${group.id}`, groupId: group.id,
      label: group.name, permissions: [...group.permissions], requiredForRecovery: group.requiredForRecovery })),
    ...serviceLassoPermissionCatalogue.map(entry => ({ kind: "permission", rowId: `permission-${entry.key}`,
      permissionId: entry.key, label: entry.label, markers: [...entry.markers] })),
    ...[...new Set(auth.policy.identityProviders.map(provider => member(provider.kind, ["zitadel"])))].map(providerKind => ({
      kind: "provider", rowId: `provider-${providerKind}`, providerKind,
    })),
  ];
}

type McpCapabilities = ReturnType<typeof getServiceLassoMcpCapabilities>;

export function projectAdminMcp(mode: McpOperatingMode, capabilities: McpCapabilities | null) {
  member(mode, ["disabled", "read-only", "guarded"]);
  const status = { kind: "status", rowId: "mcp-status", mode, enabled: mode !== "disabled",
    guardedToolsAvailable: mode === "guarded" && capabilities?.policy.guardedToolsAvailable === true,
    durableOperationsAvailable: mode !== "disabled" && capabilities?.policy.durableOperationsAvailable === true };
  if (mode === "disabled") return [status];
  if (!capabilities || capabilities.policy.operatingMode !== mode) unavailable();
  const entries = [
    ...capabilities.tools.map(tool => ({ kind: "tool", name: tool.name })),
    ...capabilities.resources.map(resource => ({ kind: "resource", name: resource.name })),
    ...capabilities.resourceTemplates.map(resource => ({ kind: "resource_template", name: resource.name })),
  ];
  return [status, ...entries.map((entry, index) => {
    if (!/^[A-Za-z][A-Za-z0-9 _.-]{0,127}$/.test(entry.name)) unavailable();
    return { ...entry, rowId: `mcp-${entry.kind}-${index}` };
  })];
}

export function projectAdminNetwork(payload: ServiceNetworkPayload, lifecycle: ServiceLifecycleState, serviceOrdinal: number) {
  const serviceId = identifier(payload.serviceId);
  const networks = new Map(payload.endpoints.filter(endpoint => endpoint.kind === "network").map(endpoint => [endpoint.id, endpoint]));
  return payload.endpoints.map((endpoint, index) => {
    let endpointProtocol = endpoint.protocol ?? endpoint.transport;
    let endpointPort = endpoint.port;
    if (endpoint.url) {
      try {
        const url = new URL(endpoint.url);
        endpointProtocol ??= url.protocol.slice(0, -1);
        endpointPort ??= url.port ? Number(url.port) : endpointProtocol === "https" ? 443 : endpointProtocol === "http" ? 80 : undefined;
      } catch { /* Unresolved declarations retain unknown protocol and port. */ }
    }
    const endpointId = endpointIdentifier(endpoint.id, index);
    const allocationId = endpoint.kind === "network" ? endpoint.id : endpoint.target;
    const allocated = lifecycle.running && port(endpointPort) !== null && allocationId !== undefined &&
      networks.get(allocationId)?.port === endpointPort && lifecycle.runtime.ports[allocationId] === endpointPort;
    return { rowId: `network-${serviceOrdinal}-${index}`, serviceId, endpointId,
      label: endpointId.startsWith("~") || !isSafeRouteMetadataText(endpoint.label) ? "Endpoint" : publicProjectionText(endpoint.label, 128),
      kind: member(endpoint.kind, endpointKinds), protocol: protocol(endpointProtocol),
      port: port(endpointPort), exposure: member(endpoint.exposure ?? "local", exposures),
      source: member(endpoint.source, endpointSources), allocated,
      availability: { supported: true, available: allocated, reasonCode: allocated ? null : "dependency_blocked" } };
  });
}

export function projectAdminInstalled(service: DiscoveredService, lifecycle: ServiceLifecycleState) {
  const serviceId = identifier(service.manifest.id);
  return { rowId: serviceId, serviceId, name: publicProjectionText(service.manifest.name, 128),
    role: member(service.manifest.role ?? "service", ["service", "provider"]),
    declaredVersion: service.manifest.version === undefined ? null : publicProjectionText(service.manifest.version, 128),
    installedVersion: lifecycle.installed && lifecycle.installArtifacts.artifact?.sourceType === "github-release" && lifecycle.installArtifacts.artifact.tag
      ? publicProjectionText(lifecycle.installArtifacts.artifact.tag, 128) : null,
    installed: lifecycle.installed, configured: lifecycle.configured, running: lifecycle.running };
}

export function projectAdminRoutes(payload: EffectiveServiceRouteMetadataSummary, running: boolean, serviceOrdinal: number) {
  return payload.routes.map((route, index) => {
    const serviceId = identifier(route.serviceId);
    const hiddenIdentity = route.serviceId === "redacted-service-id" || route.endpoint.id === "redacted-endpoint";
    const endpointId = hiddenIdentity ? `~${index}` : endpointIdentifier(route.endpoint.id, index);
    return { rowId: `route-${serviceOrdinal}-${index}`, serviceId, endpointId,
      label: endpointId.startsWith("~") || !isSafeRouteMetadataText(route.endpoint.label) ? "Endpoint" : publicProjectionText(route.endpoint.label, 128), kind: member(route.endpoint.kind, ["network", "url", "mount", "device"]),
      provider: member(route.provider, ["service-lasso-runtime", "traefik", "unsupported", "unavailable"]),
      configSource: member(route.configSource, ["service-manifest", "runtime-default", "generated-config", "unavailable", "invalid"]),
      state: member(route.state, ["active", "pending", "degraded", "invalid", "unavailable", "unknown"]),
      protocol: protocol(route.target.protocol),
      port: port(route.target.port), exposure: member(route.exposure, exposures), runtimeRunning: running,
      intentOnly: route.traefik !== undefined,
      traefik: route.traefik ? { routerName: hiddenIdentity ? `~${index}` : endpointIdentifier(route.traefik.routerName, index, 300),
        serviceName: hiddenIdentity ? `~${index}` : endpointIdentifier(route.traefik.serviceName, index, 300),
        tls: member(route.traefik.tls, ["enabled", "disabled"]), entryPoints: route.traefik.entryPoints.map(value => identifier(value)) } : null };
  });
}
