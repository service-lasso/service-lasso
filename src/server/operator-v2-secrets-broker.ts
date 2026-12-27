import type { DiscoveredService } from "../contracts/service.js";
import type {
  SecretsBrokerManagementRequest,
  SecretsBrokerManagementResponse,
} from "../runtime/broker/client.js";
import { serviceConsumesBrokerReference } from "../runtime/operator/secret-audit.js";
import { ApiError } from "./errors.js";

const states = new Set([
  "present",
  "missing",
  "denied",
  "auth_required",
  "revoked",
  "reconnect_required",
  "config_error",
  "degraded",
  "disabled",
]);
// Only the released generated-create producer uses a second namespace.
const sourceIdPattern = /^(?:management:create:broker_generated|[A-Za-z0-9@][A-Za-z0-9@._-]*(?::[A-Za-z0-9@][A-Za-z0-9@._-]*)?)$/u;
const refPattern = /^[A-Za-z0-9@._-]+(?:\/[A-Za-z0-9@._-]+)*$/u;
function unavailable(): never {
  throw new ApiError("source_unavailable", 503, "The Secrets Broker inventory is unavailable.");
}
function record(value: unknown): Record<string, unknown> {
  if (!value || typeof value !== "object" || Array.isArray(value)) unavailable();
  return value as Record<string, unknown>;
}
function name(value: unknown, pattern: RegExp, maximum: number): string {
  if (
    typeof value !== "string" ||
    Buffer.byteLength(value) > maximum ||
    !pattern.test(value) ||
    value.split("/").some((part) => part === "." || part === "..")
  )
    unavailable();
  return value;
}

/** Closed metadata projection of Service Admin's managed-secret inventory. Never resolve a value. */
export async function loadOperatorV2SecretsBrokerRows(input: {
  services: DiscoveredService[];
  management: (request: SecretsBrokerManagementRequest) => Promise<SecretsBrokerManagementResponse | null>;
}) {
  let response: SecretsBrokerManagementResponse | null;
  try {
    response = await input.management({ method: "GET", path: "/v1/management/secrets" });
  } catch {
    unavailable();
  }
  if (!response || response.statusCode !== 200) unavailable();
  const body = record(response.body);
  if (body.outcome !== "ready" || !Array.isArray(body.results) || body.results.length > 10_000) unavailable();
  const seen = new Set<string>();
  return body.results
    .map((value) => {
      const source = record(value);
      const ref = name(source.ref, refPattern, 1024);
      const provider = name(source.sourceId, sourceIdPattern, 128);
      if (seen.has(ref) || typeof source.state !== "string" || !states.has(source.state)) unavailable();
      seen.add(ref);
      const namespace = ref.includes("/") ? ref.slice(0, ref.lastIndexOf("/")) : ref;
      const serviceIds = [
        ...new Set(
          input.services
            .filter((service) => serviceConsumesBrokerReference(service, ref))
            .map((service) => name(service.manifest.id, /^@?[A-Za-z0-9][A-Za-z0-9._-]*$/u, 128)),
        ),
      ].sort();
      return { rowId: ref, provider, namespace, ref, status: source.state, serviceIds };
    })
    .sort((left, right) => left.ref.localeCompare(right.ref, "en"));
}
