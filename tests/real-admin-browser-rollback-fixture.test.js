import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { createHash } from "node:crypto";
import { access, mkdir, mkdtemp, open, readFile, readdir, rm, stat, writeFile } from "node:fs/promises";
import http from "node:http";
import os from "node:os";
import path from "node:path";
import test from "node:test";

import {
  createRealAdminBrowserSampleSource,
  FAIL_NEXT_SAMPLE_START_ENV,
  FAIL_NEXT_SAMPLE_START_PATH,
  handleFailNextSampleStartRequest,
  SAMPLE_READINESS_PORT_ENV,
  SAMPLE_START_FAILURE_EXIT_CODE,
} from "./fixtures/real-admin-browser-rollback.mjs";
import { discoverServices } from "../dist/runtime/discovery/discoverServices.js";
import { hasManagedProcess, stopAllManagedProcesses } from "../dist/runtime/execution/supervisor.js";
import { startService } from "../dist/runtime/lifecycle/actions.js";
import { getLifecycleState, resetLifecycleState, setLifecycleState } from "../dist/runtime/lifecycle/store.js";
import { createServiceRegistry } from "../dist/runtime/manager/DependencyGraph.js";
import { classifyRegisteredProcess, findProcessOwnership } from "../dist/runtime/process/registry.js";
import { createApiServer, startApiServer } from "../dist/server/index.js";
import { writeManifest } from "./test-helpers.js";
import { projectRotationExecuteFailure } from "./helpers/rotation-execute-diagnostic.mjs";

const PROCESS_TIMEOUT_MS = 5_000;
const MAX_CAPTURE_BYTES = 4_096;
const ROTATION_HTTP_TIMEOUT_MS = 60_000;
const ROLLBACK_DIAGNOSTIC_READ_TIMEOUT_MS = 1_000;
const SAFE_ANCESTRY_CATEGORIES = new Set([
  "ancestry_invalid_parent", "ancestry_predates_root", "ancestry_cycle", "ancestry_missing_parent",
  "ancestry_predates_parent", "ancestry_predates_parent_before_root", "ancestry_predates_parent_within_root",
]);
const SAFE_NATIVE_HELPER_CATEGORIES = new Set([
  "snapshot_create", "snapshot_enumerate", "snapshot_close", "changed_ancestry",
  "root_open", "root_identity", "root_time", "root_image", "root_parent", "root_command_size",
  "root_command_query", "root_command_bounds", "root_command_empty", "root_handle_close",
  "root_open_denied", "root_command_denied", "root_command_length_changed", "root_command_unsupported",
  "root_command_native_failure", "root_command_result_length", "root_command_buffer_small",
  "root_command_partial_copy", "root_command_terminating", "root_command_unsuccessful", "root_command_buffer_overflow",
  "descendant_open", "descendant_identity", "descendant_time", "descendant_image", "descendant_parent",
  "descendant_command_size", "descendant_command_query", "descendant_command_bounds", "descendant_command_empty",
  "descendant_handle_close", "descendant_open_denied", "descendant_command_denied",
  "descendant_command_length_changed", "descendant_command_unsupported", "descendant_command_native_failure",
  "descendant_command_result_length", "descendant_command_buffer_small", "descendant_command_partial_copy",
  "descendant_command_terminating", "descendant_command_unsuccessful", "descendant_command_buffer_overflow",
]);
const SAFE_REGISTRY_OWNERSHIP = new Set(["owned", "not_running", "identity_mismatch", "unknown_owner"]);

function closedRollbackRecoveryDiagnostic() {
  return {
    listener: "request_failed",
    ownershipEquality: "listener_registry_lifecycle_disagree",
    registryOwnership: "registry_unavailable",
    ancestryCategory: "not_recorded",
    nativeHelperExitCategory: "not_recorded",
    operationDigestEquality: false,
    childOutputHashes: ["unavailable", "unavailable"],
  };
}

function assertNoPathOrValueFields(value, trail = "response") {
  if (Array.isArray(value)) {
    value.forEach((entry, index) => assertNoPathOrValueFields(entry, `${trail}[${index}]`));
    return;
  }
  if (!value || typeof value !== "object") return;
  for (const [key, entry] of Object.entries(value)) {
    assert.equal(/(?:^value$|path$)/i.test(key), false, `private field ${trail}.${key} must not be returned`);
    assertNoPathOrValueFields(entry, `${trail}.${key}`);
  }
}

function waitForExit(child, timeoutMs = PROCESS_TIMEOUT_MS) {
  if (child.exitCode !== null || child.signalCode !== null) {
    return Promise.resolve({ code: child.exitCode, signal: child.signalCode });
  }
  return new Promise((resolve, reject) => {
    const timer = setTimeout(() => {
      child.kill("SIGKILL");
      reject(new Error("sample subprocess did not exit within the bounded fixture window"));
    }, timeoutMs);
    child.once("error", (error) => {
      clearTimeout(timer);
      reject(error);
    });
    child.once("exit", (code, signal) => {
      clearTimeout(timer);
      resolve({ code, signal });
    });
  });
}

function captureBounded(child) {
  let stdout = "";
  let stderr = "";
  const capture = (target, chunk) => {
    const next = target() + chunk.toString("utf8");
    if (Buffer.byteLength(next) > MAX_CAPTURE_BYTES) child.kill("SIGKILL");
    return next.slice(0, MAX_CAPTURE_BYTES);
  };
  child.stdout.on("data", (chunk) => { stdout = capture(() => stdout, chunk); });
  child.stderr.on("data", (chunk) => { stderr = capture(() => stderr, chunk); });
  return () => ({ stdout, stderr });
}

async function waitForFile(filePath, timeoutMs = PROCESS_TIMEOUT_MS) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    try {
      return await readFile(filePath, "utf8");
    } catch (error) {
      if (error?.code !== "ENOENT") throw error;
    }
    await new Promise((resolve) => setTimeout(resolve, 25));
  }
  throw new Error("sample readiness evidence was not created within the bounded fixture window");
}

async function waitForMissing(filePath, timeoutMs = PROCESS_TIMEOUT_MS) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    try {
      await access(filePath);
    } catch (error) {
      if (error?.code === "ENOENT") return;
      throw error;
    }
    await new Promise((resolve) => setTimeout(resolve, 25));
  }
  throw new Error("sample marker was not consumed within the bounded fixture window");
}

async function waitForEmptyDirectory(directoryPath, timeoutMs = PROCESS_TIMEOUT_MS) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    try {
      if ((await readdir(directoryPath)).length === 0) return;
    } catch (error) {
      if (error?.code !== "ENOENT") throw error;
    }
    await new Promise((resolve) => setTimeout(resolve, 25));
  }
  throw new Error("sample marker cleanup did not complete within the bounded fixture window");
}

async function reserveLoopbackPort() {
  const server = http.createServer();
  await new Promise((resolve, reject) => {
    server.once("error", reject);
    server.listen(0, "127.0.0.1", resolve);
  });
  const port = server.address().port;
  await new Promise((resolve, reject) => server.close((error) => error ? reject(error) : resolve()));
  return port;
}

async function waitForReady(endpoint, timeoutMs = PROCESS_TIMEOUT_MS) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    try {
      const response = await fetch(endpoint, { signal: AbortSignal.timeout(250) });
      if (response.status === 200 && (await response.json()).outcome === "sample_ready") return;
    } catch {
      // The listener is not ready yet.
    }
    await new Promise((resolve) => setTimeout(resolve, 25));
  }
  throw new Error("sample HTTP readiness was not published within the bounded fixture window");
}

function rollbackOperationDigest(operation) {
  return createHash("sha256").update(JSON.stringify({
    outcome: operation?.outcome ?? null,
    phase: operation?.phase ?? null,
    failureCode: operation?.failureCode ?? null,
    activeVersionId: operation?.activeVersionId ?? null,
    rollbackCompletedOperations: Array.isArray(operation?.rollbackCompletedOperations)
      ? operation.rollbackCompletedOperations : [],
  })).digest("hex");
}

async function boundedChildOutputHash(filePath) {
  let handle;
  try {
    const fileStats = await stat(filePath);
    if (!fileStats.isFile()) return "unavailable";
    if (fileStats.size > MAX_CAPTURE_BYTES) return "too_large";
    handle = await open(filePath, "r");
    const content = Buffer.allocUnsafe(MAX_CAPTURE_BYTES + 1);
    const { bytesRead } = await handle.read(content, 0, content.length, 0);
    if (bytesRead > MAX_CAPTURE_BYTES) return "too_large";
    return `sha256:${createHash("sha256").update(content.subarray(0, bytesRead)).digest("hex")}`;
  } catch {
    return "unavailable";
  } finally {
    await handle?.close().catch(() => undefined);
  }
}

async function captureRollbackRecoveryDiagnostic({
  endpoint, workspaceRoot, serviceId, executeOperation, readbackOperation,
  fetchImpl = fetch,
  readLifecycle = getLifecycleState,
  findOwnership = findProcessOwnership,
  classifyOwnership = classifyRegisteredProcess,
  isManaged = hasManagedProcess,
  hashChildOutput = boundedChildOutputHash,
}) {
  try {
    let listener = "request_failed";
    try {
      const response = await fetchImpl(endpoint, { signal: AbortSignal.timeout(ROLLBACK_DIAGNOSTIC_READ_TIMEOUT_MS) });
      listener = response.status === 200 ? "http_200" : response.status === 503 ? "http_503" : "other_http";
    } catch {
      // The original readiness assertion remains authoritative.
    }

    const lifecycle = readLifecycle(serviceId);
    const events = Array.isArray(lifecycle?.runtime?.startTrace?.current?.events)
      ? lifecycle.runtime.startTrace.current.events : [];
    const traceMetadata = events
      .map((event) => event?.metadata)
      .find((metadata) => typeof metadata?.windowsTreeInspectionLastRetry === "string") ?? {};
    const retry = traceMetadata.windowsTreeInspectionLastRetry;
    const ancestryCategory = typeof retry === "string" && SAFE_ANCESTRY_CATEGORIES.has(retry)
      ? retry : "not_recorded";
    const nativeHelperExitCategory = typeof retry === "string" && SAFE_NATIVE_HELPER_CATEGORIES.has(retry)
      ? retry : "not_recorded";
    let registryOwnership = "registry_unavailable";
    try {
      const entry = await findOwnership(workspaceRoot, "service", serviceId);
      if (!entry) registryOwnership = "registry_absent";
      else {
        const status = await classifyOwnership(entry, { signal: AbortSignal.timeout(ROLLBACK_DIAGNOSTIC_READ_TIMEOUT_MS) });
        registryOwnership = SAFE_REGISTRY_OWNERSHIP.has(status) ? status : "registry_unavailable";
      }
    } catch {
      // Closed diagnostic collection must not replace the fixture result.
    }
    const managed = isManaged(serviceId);
    const ownershipEquality = listener === "http_200" && lifecycle?.running === true && managed === true && registryOwnership === "owned"
      ? "listener_registry_lifecycle_agree" : "listener_registry_lifecycle_disagree";
    const operationDigest = rollbackOperationDigest(executeOperation);
    const readbackDigest = rollbackOperationDigest(readbackOperation);
    const logs = lifecycle?.runtime?.logs;
    const childOutputHashes = await Promise.all([
      hashChildOutput(logs?.stdoutPath),
      hashChildOutput(logs?.stderrPath),
    ]);
    return {
      listener,
      ownershipEquality,
      registryOwnership,
      ancestryCategory,
      nativeHelperExitCategory,
      operationDigestEquality: operationDigest === readbackDigest,
      childOutputHashes: childOutputHashes.map((value) => typeof value === "string" && /^(?:sha256:[a-f0-9]{64}|too_large|unavailable)$/.test(value) ? value : "unavailable"),
    };
  } catch {
    // A diagnostic is secondary evidence and must never mask the readiness failure.
    return closedRollbackRecoveryDiagnostic();
  }
}

async function rethrowReadinessFailureWithDiagnostic(error, diagnosticInput) {
  const diagnostic = await captureRollbackRecoveryDiagnostic(diagnosticInput);
  throw new AggregateError(
    [error],
    `Rollback recovery readiness failed; closed diagnostic: ${JSON.stringify(diagnostic)}`,
    { cause: error },
  );
}

function startSample(sampleRoot, markerPath, secretValue, readinessPort) {
  return spawn(process.execPath, [path.join(sampleRoot, "runtime", "sample.mjs")], {
    cwd: sampleRoot,
    env: {
      ...process.env,
      [FAIL_NEXT_SAMPLE_START_ENV]: markerPath,
      [SAMPLE_READINESS_PORT_ENV]: String(readinessPort),
      SAMPLE_REQUIRED_TOKEN: secretValue,
    },
    stdio: ["ignore", "pipe", "pipe"],
    windowsHide: true,
  });
}

test("secret rotation Broker injection stays unavailable without explicit test hooks", () => {
  const priorTestHooks = process.env.SERVICE_LASSO_ENABLE_TEST_HOOKS;
  delete process.env.SERVICE_LASSO_ENABLE_TEST_HOOKS;
  try {
    assert.throws(
      () => createApiServer({ secretRotationTestHooks: { brokerRuntime: {} } }),
      /Secret rotation test hooks require SERVICE_LASSO_ENABLE_TEST_HOOKS=1/,
    );
  } finally {
    if (priorTestHooks === undefined) delete process.env.SERVICE_LASSO_ENABLE_TEST_HOOKS;
    else process.env.SERVICE_LASSO_ENABLE_TEST_HOOKS = priorTestHooks;
  }
});

test("rollback recovery diagnostics stay bounded, closed, and secondary to readiness failure", async () => {
  const tempRoot = await mkdtemp(path.join(os.tmpdir(), "service-lasso-rollback-diagnostic-"));
  const oversizedPath = path.join(tempRoot, "oversized.log");
  const secret = "rollback-diagnostic-secret-sentinel";
  try {
    await writeFile(oversizedPath, Buffer.from(`${secret}${"x".repeat(MAX_CAPTURE_BYTES)}`));
    assert.equal(await boundedChildOutputHash(oversizedPath), "too_large");
    assert.equal(await boundedChildOutputHash(path.join(tempRoot, "absent.log")), "unavailable");
    assert.equal(await boundedChildOutputHash(null), "unavailable");

    const malformedDiagnostic = await captureRollbackRecoveryDiagnostic({
      endpoint: "http://diagnostic.invalid/ready",
      workspaceRoot: tempRoot,
      serviceId: "sample-service",
      executeOperation: { outcome: "rolled_back" },
      readbackOperation: { outcome: "rolled_back" },
      fetchImpl: async () => ({ status: 200 }),
      readLifecycle: () => ({
        running: true,
        runtime: { startTrace: { current: { events: [{ metadata: { windowsTreeInspectionLastRetry: secret } }] } } },
      }),
      findOwnership: async () => ({}),
      classifyOwnership: async () => secret,
      isManaged: () => true,
    });
    assert.deepEqual(malformedDiagnostic, {
      listener: "http_200",
      ownershipEquality: "listener_registry_lifecycle_disagree",
      registryOwnership: "registry_unavailable",
      ancestryCategory: "not_recorded",
      nativeHelperExitCategory: "not_recorded",
      operationDigestEquality: true,
      childOutputHashes: ["unavailable", "unavailable"],
    });
    assert.equal(JSON.stringify(malformedDiagnostic).includes(secret), false);

    const original = new Error(secret);
    await assert.rejects(
      () => rethrowReadinessFailureWithDiagnostic(original, {
        endpoint: "http://diagnostic.invalid/ready",
        workspaceRoot: tempRoot,
        serviceId: "sample-service",
        executeOperation: {},
        readbackOperation: {},
        readLifecycle: () => { throw new Error(secret); },
      }),
      (error) => error instanceof AggregateError
        && error.cause === original
        && error.errors[0] === original
        && error.message.includes(secret) === false,
    );
  } finally {
    await rm(tempRoot, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 });
  }
});

test("real browser rollback hook fails one sample start and permits the next without leaking material", async () => {
  const tempRoot = await mkdtemp(path.join(os.tmpdir(), "service-lasso-real-admin-rollback-"));
  const workspaceRoot = path.join(tempRoot, "private-workspace-sentinel");
  const sampleRoot = path.join(tempRoot, "sample-service");
  const markerDirectory = path.join(workspaceRoot, ".service-lasso", "test-fixtures");
  const markerPath = path.join(markerDirectory, "sample-start-failure.once");
  const samplePath = path.join(sampleRoot, "runtime", "sample.mjs");
  const evidencePath = path.join(sampleRoot, ".state", "browser-broker-evidence.json");
  const secretValue = "sample-secret-value-sentinel-must-not-leak-887";
  const readinessPort = await reserveLoopbackPort();
  const readinessEndpoint = `http://127.0.0.1:${readinessPort}/ready`;
  let second = null;
  const server = http.createServer(async (request, response) => {
    if (new URL(request.url ?? "/", "http://127.0.0.1").pathname === FAIL_NEXT_SAMPLE_START_PATH) {
      await handleFailNextSampleStartRequest(request, response, markerPath);
      return;
    }
    response.writeHead(404);
    response.end();
  });

  try {
    await mkdir(path.dirname(samplePath), { recursive: true });
    await writeFile(samplePath, createRealAdminBrowserSampleSource());
    await new Promise((resolve, reject) => {
      server.once("error", reject);
      server.listen(0, "127.0.0.1", resolve);
    });
    const port = server.address().port;
    const controlEndpoint = `http://127.0.0.1:${port}${FAIL_NEXT_SAMPLE_START_PATH}`;
    const wrongMethod = await fetch(controlEndpoint);
    assert.equal(wrongMethod.status, 405);
    const wrongMethodBody = await wrongMethod.json();
    assert.deepEqual(wrongMethodBody, { outcome: "method_not_allowed" });
    const bodyRejected = await fetch(controlEndpoint, { method: "POST", body: "not-allowed" });
    assert.equal(bodyRejected.status, 400);
    const bodyRejectedBody = await bodyRejected.json();
    assert.deepEqual(bodyRejectedBody, { outcome: "request_body_not_allowed" });

    const response = await fetch(controlEndpoint, {
      method: "POST",
    });
    assert.equal(response.status, 200);
    const armResult = await response.json();
    assert.deepEqual(armResult, { outcome: "sample_start_failure_armed" });
    assert.doesNotMatch(JSON.stringify(armResult), /path|value|secret|marker/i);
    const repeated = await fetch(controlEndpoint, { method: "POST" });
    assert.equal(repeated.status, 200);
    const repeatedBody = await repeated.json();
    assert.deepEqual(repeatedBody, { outcome: "sample_start_failure_already_armed" });
    const serializedControlBodies = JSON.stringify([
      wrongMethodBody,
      bodyRejectedBody,
      armResult,
      repeatedBody,
    ]);
    assert.equal(serializedControlBodies.includes(tempRoot), false);
    assert.equal(serializedControlBodies.includes(markerPath), false);
    assert.equal(serializedControlBodies.includes(secretValue), false);

    const first = startSample(sampleRoot, markerPath, secretValue, readinessPort);
    const firstOutput = captureBounded(first);
    await waitForMissing(markerPath);
    await assert.rejects(fetch(readinessEndpoint, { signal: AbortSignal.timeout(250) }));
    await waitForEmptyDirectory(markerDirectory);
    assert.equal(first.exitCode, null);
    first.kill("SIGTERM");
    const terminatedFirst = await waitForExit(first);
    assert.equal(
      (terminatedFirst.code === SAMPLE_START_FAILURE_EXIT_CODE && terminatedFirst.signal === null) ||
        (terminatedFirst.code === null && terminatedFirst.signal === "SIGTERM"),
      true,
    );
    assert.deepEqual(firstOutput(), { stdout: "", stderr: "" });
    await assert.rejects(access(markerPath), (error) => error?.code === "ENOENT");
    assert.deepEqual(await readdir(markerDirectory), []);

    second = startSample(sampleRoot, markerPath, secretValue, readinessPort);
    const secondOutput = captureBounded(second);
    await waitForReady(readinessEndpoint);
    const rawEvidence = await waitForFile(evidencePath);
    assert.equal(second.exitCode, null);
    assert.deepEqual(JSON.parse(rawEvidence), {
      present: true,
      digest: createHash("sha256").update(secretValue).digest("hex"),
    });
    second.kill("SIGTERM");
    const secondExit = await waitForExit(second);
    assert.equal(
      (secondExit.code === 0 && secondExit.signal === null) ||
        (secondExit.code === null && secondExit.signal === "SIGTERM"),
      true,
    );
    const output = secondOutput();
    assert.deepEqual(output, { stdout: "", stderr: "" });
    const serializedOutput = `${firstOutput().stdout}${firstOutput().stderr}${output.stdout}${output.stderr}`;
    assert.equal(serializedOutput.includes(tempRoot), false);
    assert.equal(serializedOutput.includes(markerPath), false);
    assert.equal(serializedOutput.includes(secretValue), false);
  } finally {
    if (second && second.exitCode === null && second.signalCode === null) {
      second.kill("SIGKILL");
      await waitForExit(second).catch(() => {});
    }
    server.closeAllConnections?.();
    if (server.listening) await new Promise((resolve) => server.close(resolve));
    await rm(tempRoot, { recursive: true, force: true });
  }
});

test("real rotation uses lifecycle readiness to roll back one failed start and restore the live service without leaks", async () => {
  const tempRoot = await mkdtemp(path.join(os.tmpdir(), "service-lasso-real-admin-rotation-readiness-"));
  const servicesRoot = path.join(tempRoot, "services");
  const workspaceRoot = path.join(tempRoot, "private-workspace-sentinel");
  const sampleRoot = path.join(servicesRoot, "sample-service");
  const markerPath = path.join(workspaceRoot, ".service-lasso", "test-fixtures", "sample-start-failure.once");
  const samplePath = path.join(sampleRoot, "runtime", "sample.mjs");
  const evidencePath = path.join(sampleRoot, ".state", "browser-broker-evidence.json");
  const readinessPort = await reserveLoopbackPort();
  const readinessEndpoint = `http://127.0.0.1:${readinessPort}/ready`;
  const ref = "sample.GENERATED_TOKEN";
  const previousValue = "sample-previous-value-sentinel-must-not-leak-887";
  const candidateValue = "sample-candidate-value-sentinel-must-not-leak-887";
  const brokerCalls = [];
  let activeVersionId = "version-previous";
  let activeValue = previousValue;
  let stagedValue = null;
  let apiServer = null;
  let controlServer = null;
  const priorTestHooks = process.env.SERVICE_LASSO_ENABLE_TEST_HOOKS;
  process.env.SERVICE_LASSO_ENABLE_TEST_HOOKS = "1";

  const brokerRuntime = {
    lookup: async ({ refs }) => refs.map((requestedRef) => ({
      ref: requestedRef,
      status: "resolved",
      value: activeValue,
    })),
    management: async ({ path: requestPath, body }) => {
      brokerCalls.push(requestPath);
      if (requestPath.endsWith("/dry-run")) {
        return { statusCode: 200, body: { outcome: "dry_run_ready", auditStatus: "audit_ready" } };
      }
      if (requestPath.endsWith("/status")) {
        return { statusCode: 200, body: { outcome: "ready", currentVersion: { versionId: activeVersionId } } };
      }
      if (requestPath.endsWith("/stage")) {
        stagedValue = body.value;
        return {
          statusCode: 200,
          body: { outcome: "staged", auditStatus: "audit_recorded", stagedVersion: { versionId: "version-candidate" } },
        };
      }
      if (requestPath.endsWith("/activate")) {
        activeVersionId = "version-candidate";
        activeValue = stagedValue;
        return {
          statusCode: 200,
          body: {
            outcome: "applied",
            applied: true,
            auditStatus: "audit_recorded",
            currentVersion: { versionId: activeVersionId },
            previousVersion: { versionId: "version-previous" },
          },
        };
      }
      if (requestPath.endsWith("/rollback")) {
        activeVersionId = "version-previous";
        activeValue = previousValue;
        return {
          statusCode: 200,
          body: {
            outcome: "rolled_back",
            applied: true,
            auditStatus: "audit_recorded",
            currentVersion: { versionId: activeVersionId },
          },
        };
      }
      throw new Error("unexpected Broker rotation operation");
    },
    probe: async () => ({ ready: true }),
    writeback: async () => { throw new Error("unexpected Broker writeback"); },
    operatorRequest: async () => { throw new Error("unexpected Broker operator request"); },
    serverEnv: {},
    transportBinding: null,
  };

  resetLifecycleState();
  try {
    await mkdir(path.dirname(samplePath), { recursive: true });
    await writeFile(samplePath, createRealAdminBrowserSampleSource());
    await writeManifest(servicesRoot, "sample-service", {
      id: "sample-service",
      name: "Sample Service",
      description: "Real lifecycle rotation readiness fixture.",
      executable: process.execPath,
      args: ["runtime/sample.mjs"],
      env: {
        SAMPLE_REQUIRED_TOKEN: "${sample.GENERATED_TOKEN}",
        [FAIL_NEXT_SAMPLE_START_ENV]: markerPath,
        [SAMPLE_READINESS_PORT_ENV]: "${READINESS_PORT}",
      },
      ports: { readiness: readinessPort },
      healthcheck: {
        type: "http",
        url: "http://127.0.0.1:${READINESS_PORT}/ready",
        expected_status: 200,
        retries: 10,
        interval: 100,
        timeout: 500,
      },
      broker: {
        imports: [{
          namespace: "services/sample-service",
          ref,
          as: "SAMPLE_REQUIRED_TOKEN",
          required: true,
          onChange: { mode: "restart" },
        }],
      },
    });

    apiServer = await startApiServer({
      port: 0,
      servicesRoot,
      workspaceRoot,
      secretRotationTestHooks: { brokerRuntime },
    });

    const services = await discoverServices(servicesRoot);
    const sample = services.find((service) => service.manifest.id === "sample-service");
    assert.ok(sample);
    const registry = createServiceRegistry(services);
    const current = getLifecycleState("sample-service");
    setLifecycleState("sample-service", { ...current, installed: true, configured: true });
    const plannedPorts = Object.fromEntries(apiServer.endpointAllocationPlan.endpoints
      .filter((endpoint) => endpoint.ownerType === "service" && endpoint.ownerId === "sample-service")
      .map((endpoint) => [endpoint.endpointId, endpoint.port]));
    const initialStart = await startService(sample, registry, {
      workspaceRoot,
      brokerRuntime,
      plannedPorts,
      runtimeGenerationId: apiServer.generationId,
      runtimeInstanceId: apiServer.instanceId,
      allocationRevision: apiServer.endpointAllocationPlan.allocationId,
    });
    assert.equal(initialStart.ok, true);
    assert.equal(initialStart.state.running, true);
    assert.equal(hasManagedProcess("sample-service"), true);
    await waitForReady(readinessEndpoint);
    assert.deepEqual(JSON.parse(await readFile(evidencePath, "utf8")), {
      present: true,
      digest: createHash("sha256").update(previousValue).digest("hex"),
    });

    controlServer = http.createServer(async (request, response) => {
      if (new URL(request.url ?? "/", "http://127.0.0.1").pathname === FAIL_NEXT_SAMPLE_START_PATH) {
        await handleFailNextSampleStartRequest(request, response, markerPath);
        return;
      }
      response.writeHead(404);
      response.end();
    });
    await new Promise((resolve, reject) => {
      controlServer.once("error", reject);
      controlServer.listen(0, "127.0.0.1", resolve);
    });
    const controlPort = controlServer.address().port;
    const armResponse = await fetch(`http://127.0.0.1:${controlPort}${FAIL_NEXT_SAMPLE_START_PATH}`, {
      method: "POST",
      signal: AbortSignal.timeout(PROCESS_TIMEOUT_MS),
    });
    assert.equal(armResponse.status, 200);
    const armed = await armResponse.json();
    assert.deepEqual(armed, { outcome: "sample_start_failure_armed" });
    assert.doesNotMatch(JSON.stringify(armed), /path|value|secret|marker/i);

    const planResponse = await fetch(`${apiServer.url}/api/secrets/rotation-plan?ref=${encodeURIComponent(ref)}`, {
      signal: AbortSignal.timeout(PROCESS_TIMEOUT_MS),
    });
    assert.equal(planResponse.status, 200);
    const plan = await planResponse.json();
    assert.equal(plan.status, "ready");
    const operationId = "real-browser-http-readiness-rollback";
    let executeRequestCount = 0;
    const executeStartedAt = Date.now();
    executeRequestCount += 1;
    const executeResponse = await fetch(`${apiServer.url}/api/secrets/rotation/execute`, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({
        operationId,
        ref,
        planFingerprint: plan.planFingerprint,
        reason: "bounded real browser automatic rollback qualification",
        confirm: true,
        value: candidateValue,
      }),
      signal: AbortSignal.timeout(ROTATION_HTTP_TIMEOUT_MS),
    });
    const executeElapsedMs = Date.now() - executeStartedAt;
    const rawExecuteBody = await executeResponse.text();
    assert.equal(Buffer.byteLength(rawExecuteBody) <= 64 * 1024, true);
    let closedFailureDiagnostic;
    if (executeResponse.status !== 200) {
      let lifecycle;
      let managed;
      try { lifecycle = getLifecycleState("sample-service"); } catch { /* unavailable */ }
      try { managed = hasManagedProcess("sample-service"); } catch { /* unavailable */ }
      closedFailureDiagnostic = projectRotationExecuteFailure(rawExecuteBody, brokerCalls, lifecycle, managed);
    }
    assert.equal(executeResponse.status, 200, closedFailureDiagnostic && `closed rotation diagnostic: ${JSON.stringify(closedFailureDiagnostic)}`);
    assert.equal(executeRequestCount, 1);
    assert.equal(executeElapsedMs < ROTATION_HTTP_TIMEOUT_MS, true);
    const executeBody = JSON.parse(rawExecuteBody);
    const operation = executeBody.operation;

    assert.equal(operation.outcome, "rolled_back");
    assert.equal(operation.phase, "rolled_back");
    assert.equal(operation.failureCode, "rotation_consumer_not_ready");
    assert.equal(operation.activeVersionId, "version-previous");
    assert.deepEqual(operation.rollbackCompletedOperations, ["sample-service:restart:"]);
    const readbackResponse = await fetch(
      `${apiServer.url}/api/secrets/rotation/operations/${encodeURIComponent(operationId)}`,
      { signal: AbortSignal.timeout(PROCESS_TIMEOUT_MS) },
    );
    assert.equal(readbackResponse.status, 200);
    const rawReadbackBody = await readbackResponse.text();
    assert.equal(Buffer.byteLength(rawReadbackBody) <= 64 * 1024, true);
    const readback = JSON.parse(rawReadbackBody);
    assert.equal(readback.operation.operationId, operationId);
    assert.equal(readback.operation.outcome, "rolled_back");
    assert.equal(readback.operation.phase, "rolled_back");
    assert.equal(readback.operation.failureCode, "rotation_consumer_not_ready");
    assert.equal(readback.operation.activeVersionId, "version-previous");
    assert.deepEqual(readback.operation.rollbackCompletedOperations, ["sample-service:restart:"]);
    assert.deepEqual(brokerCalls, [
      "/v1/management/secrets/rotation/dry-run",
      "/v1/management/secrets/rotation/status",
      "/v1/management/secrets/rotation/stage",
      "/v1/management/secrets/rotation/activate",
      "/v1/management/secrets/rotation/rollback",
    ]);
    await assert.rejects(access(markerPath), (error) => error?.code === "ENOENT");
    assert.equal(activeVersionId, "version-previous");
    assert.equal(activeValue, previousValue);
    assert.equal(getLifecycleState("sample-service").running, true);
    assert.equal(hasManagedProcess("sample-service"), true);
    let rollbackRecoveryDiagnostic;
    try {
      await waitForReady(readinessEndpoint);
    } catch (error) {
      await rethrowReadinessFailureWithDiagnostic(error, {
        endpoint: readinessEndpoint,
        workspaceRoot,
        serviceId: "sample-service",
        executeOperation: operation,
        readbackOperation: readback.operation,
      });
    }
    rollbackRecoveryDiagnostic = await captureRollbackRecoveryDiagnostic({
      endpoint: readinessEndpoint,
      workspaceRoot,
      serviceId: "sample-service",
      executeOperation: operation,
      readbackOperation: readback.operation,
    });
    assert.deepEqual(rollbackRecoveryDiagnostic, {
      listener: "http_200",
      ownershipEquality: "listener_registry_lifecycle_agree",
      registryOwnership: "owned",
      ancestryCategory: "not_recorded",
      nativeHelperExitCategory: "not_recorded",
      operationDigestEquality: true,
      childOutputHashes: [
        "sha256:e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
        "sha256:e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
      ],
    });
    const serializedDiagnostic = JSON.stringify(rollbackRecoveryDiagnostic);
    for (const forbidden of [tempRoot, workspaceRoot, markerPath, previousValue, candidateValue]) {
      assert.equal(serializedDiagnostic.includes(forbidden), false);
    }
    assert.deepEqual(JSON.parse(await readFile(evidencePath, "utf8")), {
      present: true,
      digest: createHash("sha256").update(previousValue).digest("hex"),
    });

    const safeOutput = JSON.stringify({ armed, plan, executeBody, readback });
    assertNoPathOrValueFields({ armed, plan, executeBody, readback });
    for (const forbidden of [tempRoot, workspaceRoot, markerPath, previousValue, candidateValue]) {
      assert.equal(safeOutput.includes(forbidden), false);
    }
    const lifecycle = getLifecycleState("sample-service");
    const processOutput = await Promise.all([
      readFile(lifecycle.runtime.logs.stdoutPath, "utf8"),
      readFile(lifecycle.runtime.logs.stderrPath, "utf8"),
    ]);
    assert.deepEqual(processOutput, ["", ""]);
  } finally {
    if (apiServer) await apiServer.stop().catch(() => undefined);
    controlServer?.closeAllConnections?.();
    if (controlServer?.listening) await new Promise((resolve) => controlServer.close(resolve));
    await stopAllManagedProcesses().catch(() => undefined);
    if (priorTestHooks === undefined) delete process.env.SERVICE_LASSO_ENABLE_TEST_HOOKS;
    else process.env.SERVICE_LASSO_ENABLE_TEST_HOOKS = priorTestHooks;
    resetLifecycleState();
    await rm(tempRoot, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 });
  }
});
