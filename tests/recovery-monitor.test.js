import test from "node:test";
import assert from "node:assert/strict";
import { createServer } from "node:http";
import { once } from "node:events";
import { access, rm } from "node:fs/promises";
import { discoverServices } from "../dist/runtime/discovery/discoverServices.js";
import {
  hasManagedProcess,
  stopAllManagedProcesses,
  waitForManagedProcessFinalization,
} from "../dist/runtime/execution/supervisor.js";
import {
  configService,
  hasPendingSupervisionRestart,
  installService,
  startService,
} from "../dist/runtime/lifecycle/actions.js";
import { getLifecycleState, markServiceDetached, resetLifecycleState, setLifecycleState } from "../dist/runtime/lifecycle/store.js";
import { createServiceRegistry } from "../dist/runtime/manager/DependencyGraph.js";
import { createRuntimeServiceMonitor } from "../dist/runtime/recovery/monitor.js";
import { rehydrateDiscoveredServices } from "../dist/runtime/state/rehydrate.js";
import { readStoredState } from "../dist/runtime/state/readState.js";
import { writeServiceState } from "../dist/runtime/state/writeState.js";
import { startApiServer } from "../dist/server/index.js";
import { readAuditEvents } from "../dist/runtime/audit/store.js";
import { makeTempServicesRoot, writeExecutableFixtureService } from "./test-helpers.js";

async function waitFor(readinessCheck, timeoutMs = 15_000) {
  const startedAt = Date.now();

  while (Date.now() - startedAt < timeoutMs) {
    const result = await readinessCheck();
    if (result) {
      return result;
    }
    await new Promise((resolve) => setTimeout(resolve, 25));
  }

  throw new Error("Timed out waiting for monitor test readiness.");
}

async function prepareRegistry(servicesRoot) {
  const discovered = await discoverServices(servicesRoot);
  await rehydrateDiscoveredServices(discovered);
  return createServiceRegistry(discovered);
}

async function installConfigStart(service, registry) {
  const install = await installService(service, registry);
  await writeServiceState(service, install.state);
  const config = await configService(service, registry);
  await writeServiceState(service, config.state);
  const start = await startService(service, registry);
  await writeServiceState(service, start.state);
}

test("runtime monitor defers to an in-flight automatic supervision restart", async () => {
  const { tempRoot, servicesRoot } = await makeTempServicesRoot("service-lasso-monitor-crash-");

  try {
    await writeExecutableFixtureService(servicesRoot, "crash-restart-service", {
      autoExitMs: 200,
      exitCode: 2,
      monitoring: {
        enabled: true,
        intervalSeconds: 1,
      },
      restartPolicy: {
        enabled: true,
        onCrash: true,
        maxAttempts: 1,
        backoffSeconds: 1,
      },
    });

    const registry = await prepareRegistry(servicesRoot);
    const service = registry.getById("crash-restart-service");
    assert.ok(service);
    await installConfigStart(service, registry);

    await waitFor(() => (
      getLifecycleState("crash-restart-service").runtime.lastTermination === "crashed"
      && hasPendingSupervisionRestart("crash-restart-service")
    ));

    const monitor = createRuntimeServiceMonitor({
      registry,
      logger: { log: () => undefined, warn: () => undefined },
    });
    const events = await monitor.runOnce();
    const event = events.find((entry) => entry.serviceId === "crash-restart-service");

    assert.equal(event?.action, "skip");
    assert.equal(event?.reason, "in_flight");
    const restartedState = await waitFor(() => {
      const state = getLifecycleState("crash-restart-service");
      return state.runtime.supervision.lastRestartResult === "started" ? state : null;
    });
    assert.equal(restartedState.runtime.supervision.lastRestartResult, "started");
    const stored = await readStoredState(service.serviceRoot);
    assert.ok(stored.recovery.events.some((entry) => entry.kind === "restart" && entry.ok));
  } finally {
    await stopAllManagedProcesses();
    await rm(tempRoot, { recursive: true, force: true });
  }
});

test("runtime shutdown cancels a scheduled supervision restart before returning", async () => {
  const { tempRoot, servicesRoot } = await makeTempServicesRoot("service-lasso-monitor-shutdown-");
  let removed = false;

  try {
    await writeExecutableFixtureService(servicesRoot, "shutdown-restart-service", {
      autoExitMs: 100,
      exitCode: 2,
      restartPolicy: {
        enabled: true,
        onCrash: true,
        maxAttempts: 1,
        backoffSeconds: 1,
      },
    });

    const registry = await prepareRegistry(servicesRoot);
    const service = registry.getById("shutdown-restart-service");
    assert.ok(service);
    await installConfigStart(service, registry);
    await waitFor(() => (
      getLifecycleState("shutdown-restart-service").runtime.supervision.lastRestartResult === "scheduled"
    ));

    await stopAllManagedProcesses();
    await rm(tempRoot, { recursive: true, force: true });
    removed = true;
    await new Promise((resolve) => setTimeout(resolve, 1_200));

    assert.equal(hasManagedProcess("shutdown-restart-service"), false);
    await assert.rejects(access(tempRoot), { code: "ENOENT" });
  } finally {
    await stopAllManagedProcesses();
    if (!removed) {
      await rm(tempRoot, { recursive: true, force: true });
    }
  }
});

test("runtime monitor skips restart when maxAttempts is already exhausted", async () => {
  const { tempRoot, servicesRoot } = await makeTempServicesRoot("service-lasso-monitor-max-");

  try {
    await writeExecutableFixtureService(servicesRoot, "max-attempt-service", {
      autoExitMs: 100,
      exitCode: 2,
      monitoring: {
        enabled: true,
      },
      restartPolicy: {
        enabled: true,
        onCrash: true,
        maxAttempts: 0,
      },
    });

    const registry = await prepareRegistry(servicesRoot);
    const service = registry.getById("max-attempt-service");
    assert.ok(service);
    await installConfigStart(service, registry);

    await waitFor(() => getLifecycleState("max-attempt-service").runtime.lastTermination === "crashed");
    await waitForManagedProcessFinalization("max-attempt-service");
    assert.equal(
      getLifecycleState("max-attempt-service").runtime.supervision.lastRestartResult,
      "blocked",
    );

    const monitor = createRuntimeServiceMonitor({
      registry,
      logger: { log: () => undefined, warn: () => undefined },
    });
    const events = await monitor.runOnce();
    const event = events.find((entry) => entry.serviceId === "max-attempt-service");

    assert.equal(event?.action, "skip");
    assert.equal(event?.reason, "max_attempts");
    assert.equal(getLifecycleState("max-attempt-service").running, false);
    const stored = await readStoredState(service.serviceRoot);
    assert.equal(stored.recovery.events.at(-1).kind, "monitor");
    assert.equal(stored.recovery.events.at(-1).reason, "max_attempts");
  } finally {
    await stopAllManagedProcesses();
    await rm(tempRoot, { recursive: true, force: true });
  }
});

test("runtime monitor persists condition transitions instead of heartbeat duplicates", async () => {
  const { tempRoot, servicesRoot } = await makeTempServicesRoot("service-lasso-monitor-dedupe-");

  try {
    const { serviceRoot } = await writeExecutableFixtureService(servicesRoot, "monitor-dedupe-service", {
      monitoring: { enabled: false },
      restartPolicy: { enabled: true, onCrash: true },
    });
    const registry = await prepareRegistry(servicesRoot);
    const monitor = createRuntimeServiceMonitor({
      registry,
      logger: { log: () => undefined, warn: () => undefined },
    });

    const first = await monitor.runOnce();
    const second = await monitor.runOnce();
    const stored = await readStoredState(serviceRoot);

    assert.equal(first[0].reason, "monitoring_disabled");
    assert.equal(second[0].reason, "monitoring_disabled");
    assert.equal(stored.recovery.events.length, 1);
    assert.equal(stored.recovery.events[0].reason, "monitoring_disabled");
  } finally {
    await rm(tempRoot, { recursive: true, force: true });
  }
});

test("runtime monitor never probes or restarts a detached registration", async () => {
  resetLifecycleState();
  const { tempRoot, servicesRoot } = await makeTempServicesRoot("service-lasso-monitor-detached-");
  let probes = 0;
  const target = createServer((_request, response) => { probes++; response.end("ok"); });
  target.listen(0, "127.0.0.1");
  await once(target, "listening");

  try {
    const { serviceRoot } = await writeExecutableFixtureService(servicesRoot, "detached-monitor-service", {
      healthcheck: { type: "http", url: `http://127.0.0.1:${target.address().port}/health` },
      monitoring: { enabled: true },
      restartPolicy: { enabled: true, onCrash: true, onUnhealthy: true, maxAttempts: 1 },
    });
    const registry = await prepareRegistry(servicesRoot);
    const current = getLifecycleState("detached-monitor-service");
    setLifecycleState("detached-monitor-service", {
      ...current,
      installed: true,
      configured: true,
      running: true,
      runtime: { ...current.runtime, lastTermination: null },
    });
    markServiceDetached(serviceRoot);

    const monitor = createRuntimeServiceMonitor({
      registry,
      logger: { log: () => undefined, warn: () => undefined },
    });
    const events = await monitor.runOnce();

    assert.deepEqual(events, []);
    assert.equal(probes, 0, "detached registration must never be probed");
    assert.equal(hasManagedProcess("detached-monitor-service"), false, "detached registration must never be restarted");
    assert.equal(getLifecycleState("detached-monitor-service").running, true, "monitor must not mutate detached lifecycle state");
  } finally {
    await stopAllManagedProcesses();
    target.closeAllConnections();
    await new Promise((resolve) => target.close(resolve));
    resetLifecycleState();
    await rm(tempRoot, { recursive: true, force: true });
  }
});

test("API server can start and stop the opt-in runtime monitor cleanly", async () => {
  const { tempRoot, servicesRoot } = await makeTempServicesRoot("service-lasso-monitor-server-");
  const apiServer = await startApiServer({
    port: 0,
    servicesRoot,
    monitor: true,
    monitorIntervalMs: 10,
  });

  try {
    assert.ok(apiServer.monitor);
  } finally {
    await apiServer.stop();
    await rm(tempRoot, { recursive: true, force: true });
  }
});

/**
 * Seeds a crashed, installed service so permission denial can be proven without spawn.
 */
function crashedInstalledState(serviceId) {
  const current = getLifecycleState(serviceId);
  return {
    ...current,
    installed: true,
    configured: true,
    running: false,
    runtime: {
      ...current.runtime,
      lastTermination: "crashed",
    },
  };
}

test("runtime monitor denies ungranted and unconfirmed restart without mutation", async () => {
  resetLifecycleState();
  const { tempRoot, servicesRoot } = await makeTempServicesRoot("service-lasso-monitor-permission-");

  try {
    const { serviceRoot } = await writeExecutableFixtureService(servicesRoot, "permission-deny-service", {
      monitoring: { enabled: true },
      restartPolicy: { enabled: true, onCrash: true, maxAttempts: 2 },
    });
    const registry = await prepareRegistry(servicesRoot);
    setLifecycleState("permission-deny-service", crashedInstalledState("permission-deny-service"));

    const denied = createRuntimeServiceMonitor({
      registry,
      logger: { log: () => undefined, warn: () => undefined },
      permission: {
        actor: { type: "system", id: "runtime-recovery-monitor", permissions: [] },
      },
    });
    const deniedEvents = await denied.runOnce();
    assert.equal(deniedEvents[0].action, "skip");
    assert.equal(deniedEvents[0].reason, "restart_failed");
    assert.equal(getLifecycleState("permission-deny-service").running, false);
    assert.equal(hasManagedProcess("permission-deny-service"), false);

    const unconfirmed = createRuntimeServiceMonitor({
      registry,
      logger: { log: () => undefined, warn: () => undefined },
      permission: { confirmed: false },
    });
    const unconfirmedEvents = await unconfirmed.runOnce();
    assert.equal(unconfirmedEvents[0].action, "skip");
    assert.equal(unconfirmedEvents[0].reason, "restart_failed");
    assert.equal(getLifecycleState("permission-deny-service").running, false);
    assert.equal(hasManagedProcess("permission-deny-service"), false);

    const audit = await readAuditEvents({ serviceRoots: [serviceRoot] });
    const decisions = audit.events.filter((event) => event.action === "permission.decision");
    assert.ok(
      decisions.some(
        (event) =>
          event.actor === "runtime-recovery-monitor"
          && event.reason === "permission_not_granted"
          && event.source === "runtime-system",
      ),
    );
    assert.ok(
      decisions.some(
        (event) =>
          event.actor === "runtime-recovery-monitor"
          && event.reason === "confirmation_required"
          && event.source === "runtime-system",
      ),
    );
    assert.equal(audit.rawMaterialReturned, false);
  } finally {
    await stopAllManagedProcesses();
    resetLifecycleState();
    await rm(tempRoot, { recursive: true, force: true });
  }
});
