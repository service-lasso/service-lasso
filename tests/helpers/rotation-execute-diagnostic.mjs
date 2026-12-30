// Fixture-only projection. Inputs may contain secrets or paths; output is a
// closed set of categories and never includes input text or identifiers.
const MAX_BODY_BYTES = 64 * 1024;
const failureCodes = new Set([
  "secrets_broker_not_ready", "broker_rotation_rejected", "broker_rotation_stage_failed",
  "broker_rotation_activate_failed", "rotation_consumer_not_ready", "rotation_consumer_action_failed",
  "rotation_owner_action_failed", "rotation_owner_rollback_failed", "rotation_owner_rollback_blocked",
  "rotation_rollback_unavailable", "rotation_rollback_failed", "rotation_rollback_blocked",
  "rotation_execution_failed", "internal_error",
]);
const operationPhases = new Set(["planned", "staged", "consumers_stopped", "activated", "converging", "committed", "rolling_back", "rolled_back", "blocked"]);
const outcomes = new Set(["in_progress", "committed", "rolled_back", "blocked"]);
const tracePhases = new Set(["dependency_resolution", "port_selection", "artifact_acquisition", "env_merge", "process_spawn", "health_check", "terminal_outcome"]);
const traceStatuses = new Set(["running", "succeeded", "failed", "blocked", "completed", "skipped"]);
const brokerNames = new Map([
  ["/v1/management/secrets/rotation/dry-run", "dry_run"],
  ["/v1/management/secrets/rotation/status", "status"],
  ["/v1/management/secrets/rotation/stage", "stage"],
  ["/v1/management/secrets/rotation/activate", "activate"],
  ["/v1/management/secrets/rotation/rollback", "rollback"],
]);

function category(value, allowed) {
  return value === null || value === undefined ? "unavailable" : allowed.has(value) ? value : "other";
}

function record(value) {
  return value !== null && typeof value === "object" && !Array.isArray(value);
}

export function projectRotationExecuteFailure(body, brokerCalls, lifecycle, managed) {
  const result = {
    responseShape: "unavailable", errorCode: "unavailable", operationPhase: "unavailable",
    operationOutcome: "unavailable", operationFailureCode: "unavailable", brokerCalls: ["unavailable"],
    lifecycleRunning: "unavailable", managed: "unavailable", tracePhase: "unavailable", traceStatus: "unavailable",
    traceTerminalStatus: "unavailable", traceFailurePhase: "unavailable", traceFailureStatus: "unavailable", traceCoverage: "unavailable",
  };
  try {
    if (typeof body === "string") {
      if (Buffer.byteLength(body) > MAX_BODY_BYTES) result.responseShape = "oversized";
      else {
        let parsed;
        try { parsed = JSON.parse(body); } catch { result.responseShape = "malformed"; }
        if (record(parsed)) {
          const hasError = typeof parsed.error === "string";
          const hasOperation = record(parsed.operation);
          if (hasError && hasOperation) result.responseShape = "ambiguous";
          else if (hasError) {
            result.responseShape = "api_error";
            result.errorCode = category(parsed.error, failureCodes);
          } else if (hasOperation) {
            result.responseShape = "operation";
            result.operationPhase = category(parsed.operation.phase, operationPhases);
            result.operationOutcome = category(parsed.operation.outcome, outcomes);
            result.operationFailureCode = category(parsed.operation.failureCode, failureCodes);
          } else result.responseShape = "other";
        } else if (parsed !== undefined) result.responseShape = "other";
      }
    }
    if (Array.isArray(brokerCalls)) {
      result.brokerCalls = brokerCalls.length > 8 ? ["other"] : brokerCalls.map((call) => brokerNames.get(call) ?? "other");
    }
    if (typeof lifecycle?.running === "boolean") result.lifecycleRunning = lifecycle.running ? "yes" : "no";
    if (typeof managed === "boolean") result.managed = managed ? "yes" : "no";
    const events = lifecycle?.runtime?.startTrace?.current?.events;
    if (Array.isArray(events) && events.length > 0) {
      const last = events[events.length - 1];
      result.tracePhase = category(last?.phase, tracePhases);
      result.traceStatus = category(last?.status, traceStatuses);
      const start = Math.max(0, events.length - 64);
      result.traceCoverage = start === 0 ? "complete" : "truncated";
      for (let index = events.length - 1; index >= start; index -= 1) {
        const event = events[index];
        if (event?.phase === "terminal_outcome" && result.traceTerminalStatus === "unavailable") {
          result.traceTerminalStatus = category(event.status, traceStatuses);
        }
        if (result.traceFailurePhase === "unavailable" && event?.phase !== "terminal_outcome" &&
            tracePhases.has(event?.phase) && (event?.status === "failed" || event?.status === "blocked")) {
          result.traceFailurePhase = event.phase;
          result.traceFailureStatus = event.status;
        }
      }
    }
  } catch {
    // Observational failure must not replace the original status assertion.
  }
  return result;
}
