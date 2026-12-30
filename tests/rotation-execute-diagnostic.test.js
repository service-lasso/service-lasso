import test from "node:test";
import assert from "node:assert/strict";
import { projectRotationExecuteFailure } from "./helpers/rotation-execute-diagnostic.mjs";

const calls = ["/v1/management/secrets/rotation/dry-run", "/v1/management/secrets/rotation/status", "/v1/management/secrets/rotation/stage", "/v1/management/secrets/rotation/activate", "/v1/management/secrets/rotation/rollback"];

test("projects only closed categories from a real-shaped execute failure", () => {
  const sentinel = "private-path-and-secret-sentinel-2745";
  const body = JSON.stringify({ error: "rotation_rollback_blocked", message: sentinel, path: sentinel, value: sentinel });
  const lifecycle = { running: false, runtime: { startTrace: { current: { events: [{ phase: "process_spawn", status: "failed", message: sentinel, metadata: { path: sentinel } }] } } } };
  const actual = projectRotationExecuteFailure(body, calls, lifecycle, true);
  assert.equal(actual.responseShape, "api_error");
  assert.equal(actual.errorCode, "rotation_rollback_blocked");
  assert.deepEqual(actual.brokerCalls, ["dry_run", "status", "stage", "activate", "rollback"]);
  assert.equal(actual.lifecycleRunning, "no");
  assert.equal(actual.managed, "yes");
  assert.equal(actual.tracePhase, "process_spawn");
  assert.equal(actual.traceStatus, "failed");
  assert.equal(actual.traceFailurePhase, "process_spawn");
  assert.equal(actual.traceFailureStatus, "failed");
  assert.equal(actual.traceCoverage, "complete");
  assert.equal(JSON.stringify(actual).includes(sentinel), false);
});

test("terminal outcome does not hide the bounded preceding failure phase", () => {
  for (const phase of ["process_spawn", "health_check"]) {
    const lifecycle = { runtime: { startTrace: { current: { events: [
      { phase, status: "failed", message: "private-sentinel-2745" },
      { phase: "terminal_outcome", status: "failed" },
    ] } } } };
    const result = projectRotationExecuteFailure('{}', [], lifecycle, false);
    assert.equal(result.tracePhase, "terminal_outcome");
    assert.equal(result.traceTerminalStatus, "failed");
    assert.equal(result.traceFailurePhase, phase);
    assert.equal(result.traceFailureStatus, "failed");
    assert.equal(result.traceCoverage, "complete");
    assert.equal(JSON.stringify(result).includes("private-sentinel-2745"), false);
  }
  const events = [{ phase: "process_spawn", status: "failed" }, ...Array.from({ length: 64 }, () => ({ phase: "health_check", status: "completed" }))];
  const result = projectRotationExecuteFailure('{}', [], { runtime: { startTrace: { current: { events } } } }, false);
  assert.equal(result.traceCoverage, "truncated");
  assert.equal(result.traceFailurePhase, "unavailable");
});

test("closed operation, malformed, oversized and unrecognized inputs refuse arbitrary data", () => {
  const blocked = projectRotationExecuteFailure(JSON.stringify({ operation: { phase: "blocked", outcome: "blocked", failureCode: "rotation_consumer_not_ready", ref: "private" } }), [], undefined, undefined);
  assert.equal(blocked.responseShape, "operation");
  assert.equal(blocked.operationPhase, "blocked");
  assert.equal(blocked.operationOutcome, "blocked");
  assert.equal(blocked.operationFailureCode, "rotation_consumer_not_ready");
  assert.equal(projectRotationExecuteFailure("{", [], null, null).responseShape, "malformed");
  assert.equal(projectRotationExecuteFailure("x".repeat(65537), [], null, null).responseShape, "oversized");
  const secret = "private-sentinel-2745";
  const unknown = projectRotationExecuteFailure(JSON.stringify({ operation: { phase: secret, outcome: secret, failureCode: secret }, error: secret }), [secret], { running: secret }, secret);
  assert.equal(unknown.responseShape, "ambiguous");
  assert.deepEqual(unknown.brokerCalls, ["other"]);
  assert.equal(JSON.stringify(unknown).includes(secret), false);
  assert.equal(projectRotationExecuteFailure(JSON.stringify({ error: secret }), [], {}, false).errorCode, "other");
  assert.deepEqual(projectRotationExecuteFailure("{}", Array(9).fill(secret), {}, false).brokerCalls, ["other"]);
});
