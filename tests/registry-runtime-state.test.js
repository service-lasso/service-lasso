import test from "node:test";
import assert from "node:assert/strict";
import { lifecycleFailureDiagnostic } from "./lifecycle-failure-diagnostics.js";
import os from "node:os";
import path from "node:path";
import { execFile } from "node:child_process";
import { promisify } from "node:util";
import { mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { discoverServices } from "../dist/runtime/discovery/discoverServices.js";
import { DependencyGraph, createServiceRegistry } from "../dist/runtime/manager/DependencyGraph.js";
import { startApiServer as startRuntimeApiServer } from "../dist/server/index.js";
import { getLifecycleState, resetLifecycleState } from "../dist/runtime/lifecycle/store.js";
import {
  beginRuntimeGeneration,
  createRuntimeInstanceSnapshot,
  getRuntimeGenerationRegistryPath,
  getRuntimeInstanceStatePath,
  readRuntimeGenerationRegistry,
  readRuntimeInstanceRegistry,
  publishRuntimeGeneration,
  refreshRuntimeInstanceLease,
  registerRuntimeInstance,
} from "../dist/runtime/instance/registry.js";
import { recordProcessOwnership } from "../dist/runtime/process/registry.js";
import { clearPersistedFixtureState, makeTempServicesRoot, writeExecutableFixtureService } from "./test-helpers.js";

const servicesRoot = path.resolve("services");
const execFileAsync = promisify(execFile);
const UUID_PATTERN = /^[0-9a-f]{8}-[0-9a-f]{4}-[1-5][0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/i;

async function startApiServer(options) {
  const temporaryWorkspaceRoot = options.workspaceRoot
    ? null
    : await mkdtemp(path.join(os.tmpdir(), "service-lasso-registry-api-"));
  try {
    const server = await startRuntimeApiServer({
      ...options,
      workspaceRoot: options.workspaceRoot ?? temporaryWorkspaceRoot,
    });
    if (temporaryWorkspaceRoot) {
      const stop = server.stop;
      server.stop = async () => {
        try {
          await stop();
        } finally {
          await rm(temporaryWorkspaceRoot, { recursive: true, force: true });
        }
      };
    }
    return server;
  } catch (error) {
    if (temporaryWorkspaceRoot) {
      await rm(temporaryWorkspaceRoot, { recursive: true, force: true });
    }
    throw error;
  }
}

async function waitFor(readinessCheck, timeoutMs = 1_000) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    const result = await readinessCheck();
    if (result) {
      return result;
    }
    await new Promise((resolve) => setTimeout(resolve, 50));
  }

  throw new Error(`Condition not met within ${timeoutMs}ms`);
}

test("ServiceRegistry and DependencyGraph model dependencies and dependents", async () => {
  resetLifecycleState();
  const discovered = await discoverServices(servicesRoot);
  const registry = createServiceRegistry(discovered);
  const graph = new DependencyGraph(registry);

  assert.equal(registry.count(), 17);
  assert.equal(registry.countEnabled(), 15);
  assert.deepEqual(registry.list().filter((entry) => entry.manifest.enabled === false).map((entry) => entry.manifest.id).sort(), ["@archive", "@python"]);
  assert.equal(registry.getById("@cli")?.manifest.role, "provider");
  assert.equal(registry.getById("@tui")?.manifest.role, "provider");
  assert.ok(registry.getById("@archive"));
  assert.ok(registry.getById("@caddy"));
  assert.ok(registry.getById("@python"));
  assert.ok(registry.getById("echo-service"));
  assert.ok(registry.getById("node-sample-service"));
  assert.ok(registry.getById("@serviceadmin"));
  assert.ok(registry.getById("@secretsbroker"));
  assert.ok(registry.getById("openobserve"));
  assert.ok(registry.getById("@java"));
  assert.ok(registry.getById("@python"));
  assert.equal(registry.getById("@archive")?.manifest.enabled, false);
  assert.equal(registry.getById("@python")?.manifest.enabled, false);
  assert.equal(registry.getById("@archive")?.manifest.role, "provider");
  assert.equal(registry.getById("@archive")?.manifest.artifact?.source.repo, "service-lasso/lasso-archive");
  assert.equal(registry.getById("@archive")?.manifest.artifact?.source.tag, "2026.5.2-a223a48");
  assert.equal(registry.getById("@traefik")?.manifest.enabled, true);
  assert.equal(registry.getById("@localcert")?.manifest.role, "provider");
  assert.equal(registry.getById("@localcert")?.manifest.artifact?.source.repo, "service-lasso/lasso-localcert");
  assert.equal(registry.getById("@localcert")?.manifest.artifact?.source.tag, "2026.5.2-24e7d2f");
  assert.equal(registry.getById("@nginx")?.manifest.role, undefined);
  assert.equal(registry.getById("@nginx")?.manifest.artifact?.source.repo, "service-lasso/lasso-nginx");
  assert.equal(registry.getById("openobserve")?.manifest.artifact?.source.repo, "service-lasso/lasso-openobserve");
  assert.equal(registry.getById("openobserve")?.manifest.artifact?.source.tag, "2026.8.13-f908994");
  assert.deepEqual(registry.getById("@java")?.manifest.provides, { java: "17.0.18+8" });

  const echoSummary = graph.getServiceDependencies("echo-service");
  assert.deepEqual(echoSummary.dependencies, []);
  assert.deepEqual(echoSummary.dependents, []);

  const nodeSummary = graph.getServiceDependencies("@node");
  assert.deepEqual(nodeSummary.dependencies, []);
  assert.deepEqual(nodeSummary.dependents, ["@serviceadmin", "node-sample-service"]);

  const traefikSummary = graph.getServiceDependencies("@traefik");
  assert.deepEqual(traefikSummary.dependencies, ["@localcert", "@nginx"]);
  assert.deepEqual(traefikSummary.dependents, []);
  assert.deepEqual(graph.getStartupOrder("@traefik"), ["@java", "@localcert", "@nginx"]);

  assert.deepEqual(graph.getServiceDependencies("@localcert").dependencies, ["@java"]);
  assert.deepEqual(graph.getServiceDependencies("@localcert").dependents, ["@traefik"]);
  assert.deepEqual(graph.getServiceDependencies("@nginx").dependents, ["@traefik"]);

  const nodeSampleSummary = graph.getServiceDependencies("node-sample-service");
  assert.deepEqual(nodeSampleSummary.dependencies, ["@node"]);
  assert.deepEqual(nodeSampleSummary.dependents, []);
  assert.deepEqual(graph.getStartupOrder("node-sample-service"), ["@node"]);

  const serviceAdminSummary = graph.getServiceDependencies("@serviceadmin");
  assert.deepEqual(serviceAdminSummary.dependencies, ["@node"]);
  assert.deepEqual(serviceAdminSummary.dependents, []);
  assert.deepEqual(graph.getStartupOrder("@serviceadmin"), ["@node"]);
});

test("DependencyGraph reverse lookup classifies direct, transitive, cyclic, and missing targets", async () => {
  resetLifecycleState();
  const { tempRoot, servicesRoot } = await makeTempServicesRoot("service-lasso-reverse-deps-");

  try {
    await writeExecutableFixtureService(servicesRoot, "base-service");
    await writeExecutableFixtureService(servicesRoot, "direct-a", { depend_on: ["base-service"] });
    await writeExecutableFixtureService(servicesRoot, "direct-b", { depend_on: ["base-service"] });
    await writeExecutableFixtureService(servicesRoot, "transitive-c", { depend_on: ["direct-a", "cycle-d"] });
    await writeExecutableFixtureService(servicesRoot, "cycle-d", { depend_on: ["transitive-c"] });
    await writeExecutableFixtureService(servicesRoot, "missing-consumer", { depend_on: ["missing-provider"] });

    const registry = createServiceRegistry(await discoverServices(servicesRoot));
    const graph = new DependencyGraph(registry);
    const reverse = graph.getReverseDependencies("base-service");
    const byId = new Map(reverse.dependents.map((dependent) => [dependent.id, dependent]));

    assert.deepEqual(reverse.target, { id: "base-service", name: "base-service", exists: true });
    assert.deepEqual(reverse.summary, { total: 4, direct: 2, transitive: 2, missingTarget: false });
    assert.equal(byId.get("direct-a")?.relation, "direct");
    assert.equal(byId.get("direct-a")?.depth, 1);
    assert.deepEqual(byId.get("direct-a")?.path, ["base-service", "direct-a"]);
    assert.deepEqual(byId.get("direct-a")?.blockedBy, [
      { id: "base-service", name: "base-service", missing: false },
    ]);
    assert.equal(byId.get("transitive-c")?.relation, "transitive");
    assert.equal(byId.get("transitive-c")?.depth, 2);
    assert.deepEqual(byId.get("transitive-c")?.path, ["base-service", "direct-a", "transitive-c"]);
    assert.equal(byId.get("cycle-d")?.relation, "transitive");
    assert.deepEqual(byId.get("cycle-d")?.path, ["base-service", "direct-a", "transitive-c", "cycle-d"]);

    const missingReverse = graph.getReverseDependencies("missing-provider");
    assert.deepEqual(missingReverse.target, { id: "missing-provider", name: null, exists: false });
    assert.deepEqual(missingReverse.summary, { total: 1, direct: 1, transitive: 0, missingTarget: true });
    assert.deepEqual(missingReverse.dependents[0]?.blockedBy, [
      { id: "missing-provider", name: null, missing: true },
    ]);
  } finally {
    resetLifecycleState();
    await rm(tempRoot, { recursive: true, force: true });
  }
});

test("GET /api/services/:id returns discovered service detail with dependency context", async () => {
  resetLifecycleState();
  await clearPersistedFixtureState(servicesRoot);
  const apiServer = await startApiServer({ port: 0, servicesRoot });

  try {
    const response = await fetch(`${apiServer.url}/api/services/echo-service`);
    const body = await response.json();

    assert.equal(response.status, 200);
    assert.equal(body.service.id, "echo-service");
    assert.deepEqual(body.service.dependencies, []);
    assert.deepEqual(body.service.dependents, []);
    assert.deepEqual(body.service.providerRequirements, []);
    assert.equal(body.service.source, "manifest");
  } finally {
    await apiServer.stop();
    resetLifecycleState();
    await clearPersistedFixtureState(servicesRoot);
  }
});

test("GET /api/runtime returns runtime summary state", async () => {
  resetLifecycleState();
  await clearPersistedFixtureState(servicesRoot);
  const apiServer = await startApiServer({ port: 0, servicesRoot });

  try {
    const response = await fetch(`${apiServer.url}/api/runtime`);
    const body = await response.json();

    assert.equal(response.status, 200);
    assert.equal(body.runtime.totalServices, 17);
    assert.equal(body.runtime.enabledServices, 15);
    assert.equal(body.runtime.dependencyEdges, 5);
    assert.equal(body.runtime.servicesRoot, servicesRoot);
  } finally {
    await apiServer.stop();
    resetLifecycleState();
    await clearPersistedFixtureState(servicesRoot);
  }
});

test("runtime instance API and CLI expose distinct local instance records", async () => {
  resetLifecycleState();
  const first = await makeTempServicesRoot("service-lasso-instance-a-");
  const second = await makeTempServicesRoot("service-lasso-instance-b-");
  const registryPath = path.join(first.tempRoot, "host-registry", "instances.json");
  const previousRegistryPath = process.env.SERVICE_LASSO_INSTANCE_REGISTRY_PATH;
  process.env.SERVICE_LASSO_INSTANCE_REGISTRY_PATH = registryPath;
  let firstServer = null;
  let secondServer = null;

  try {
    const firstWorkspaceRoot = path.join(first.tempRoot, "workspace");
    const secondWorkspaceRoot = path.join(second.tempRoot, "workspace");
    await writeExecutableFixtureService(first.servicesRoot, "first-service");
    await writeExecutableFixtureService(second.servicesRoot, "second-service");

    firstServer = await startApiServer({ port: 0, servicesRoot: first.servicesRoot, workspaceRoot: firstWorkspaceRoot });
    secondServer = await startApiServer({ port: 0, servicesRoot: second.servicesRoot, workspaceRoot: secondWorkspaceRoot });

    const firstResponse = await fetch(firstServer.url + "/api/runtime/instance");
    const secondResponse = await fetch(secondServer.url + "/api/runtime/instance");
    const firstBody = await firstResponse.json();
    const secondBody = await secondResponse.json();

    assert.equal(firstResponse.status, 200);
    assert.equal(secondResponse.status, 200);
    assert.ok(firstBody.instance.instanceId.startsWith("sl_"));
    assert.ok(secondBody.instance.instanceId.startsWith("sl_"));
    assert.match(firstBody.instance.generationId, UUID_PATTERN);
    assert.match(secondBody.instance.generationId, UUID_PATTERN);
    assert.notEqual(firstBody.instance.instanceId, secondBody.instance.instanceId);
    assert.notEqual(firstBody.instance.generationId, secondBody.instance.generationId);
    assert.equal(firstBody.instance.status, "active");
    assert.equal(secondBody.instance.status, "active");
    assert.equal(firstBody.instance.pid, process.pid);
    assert.equal(secondBody.instance.pid, process.pid);
    assert.equal(firstBody.instance.apiPort, firstServer.port);
    assert.equal(secondBody.instance.apiPort, secondServer.port);
    assert.equal(firstBody.instance.servicesRoot, first.servicesRoot);
    assert.equal(secondBody.instance.workspaceRoot, secondWorkspaceRoot);
    assert.equal(secondBody.registry.path, registryPath);
    assert.equal(secondBody.registry.activeCount, 2);
    assert.equal(secondBody.registry.staleCount, 0);
    assert.equal(secondBody.registry.unknownCount, 0);
    assert.equal(secondBody.registry.instances.length, 2);
    assert.equal(typeof firstBody.instance.heartbeatAt, "string");
    assert.equal(typeof firstBody.instance.leaseExpiresAt, "string");
    assert.ok(firstBody.instance.leaseTtlMs > 0);

    const instanceFile = JSON.parse(await readFile(getRuntimeInstanceStatePath(firstWorkspaceRoot), "utf8"));
    assert.equal(instanceFile.schemaVersion, "service-lasso.runtime-instance.v2");
    assert.equal(instanceFile.version, 2);
    assert.equal(instanceFile.instance.instanceId, firstBody.instance.instanceId);
    assert.equal(instanceFile.instance.generationId, firstBody.instance.generationId);
    assert.equal(instanceFile.instance.apiUrl, firstServer.url);

    const cli = await execFileAsync(
      process.execPath,
      [
        path.resolve("dist", "cli.js"),
        "instance",
        "--services-root",
        first.servicesRoot,
        "--workspace-root",
        firstWorkspaceRoot,
        "--json",
      ],
      {
        env: {
          ...process.env,
          SERVICE_LASSO_INSTANCE_REGISTRY_PATH: registryPath,
        },
      },
    );
    const cliBody = JSON.parse(cli.stdout);
    assert.equal(cliBody.instance.instanceId, firstBody.instance.instanceId);
    assert.equal(cliBody.instance.generationId, firstBody.instance.generationId);
    assert.equal(cliBody.registry.activeCount, 2);
    assert.equal(cliBody.registry.unknownCount, 0);
  } finally {
    if (firstServer) await firstServer.stop();
    if (secondServer) await secondServer.stop();
    if (previousRegistryPath === undefined) {
      delete process.env.SERVICE_LASSO_INSTANCE_REGISTRY_PATH;
    } else {
      process.env.SERVICE_LASSO_INSTANCE_REGISTRY_PATH = previousRegistryPath;
    }
    resetLifecycleState();
    await rm(first.tempRoot, { recursive: true, force: true });
    await rm(second.tempRoot, { recursive: true, force: true });
  }
});

test("one workspace rejects a second live generation and retains terminal generation history", async () => {
  resetLifecycleState();
  const fixture = await makeTempServicesRoot("service-lasso-generation-authority-");
  const workspaceRoot = path.join(fixture.tempRoot, "workspace");
  const registryPath = path.join(fixture.tempRoot, "host-registry", "instances.json");
  const previousRegistryPath = process.env.SERVICE_LASSO_INSTANCE_REGISTRY_PATH;
  process.env.SERVICE_LASSO_INSTANCE_REGISTRY_PATH = registryPath;
  let firstServer = null;
  let secondServer = null;

  try {
    await writeExecutableFixtureService(fixture.servicesRoot, "generation-service");
    firstServer = await startApiServer({ port: 0, servicesRoot: fixture.servicesRoot, workspaceRoot });
    const firstBody = await (await fetch(`${firstServer.url}/api/runtime/instance`)).json();
    const firstGenerationId = firstBody.instance.generationId;

    await assert.rejects(
      () => startApiServer({ port: 0, servicesRoot: fixture.servicesRoot, workspaceRoot }),
      (error) => {
        assert.equal(error.code, "runtime_generation_active");
        assert.match(error.message, new RegExp(firstGenerationId));
        return true;
      },
    );
    const whileRunning = await readRuntimeGenerationRegistry(workspaceRoot);
    assert.equal(whileRunning.activeGenerationId, firstGenerationId);
    assert.equal(whileRunning.generations.length, 1);
    assert.equal(whileRunning.generations[0].phase, "running");

    await firstServer.stop();
    firstServer = null;
    const stopped = await readRuntimeGenerationRegistry(workspaceRoot);
    assert.equal(stopped.activeGenerationId, null);
    assert.equal(stopped.generations[0].phase, "stopped");
    assert.equal(typeof stopped.generations[0].finishedAt, "string");

    secondServer = await startApiServer({ port: 0, servicesRoot: fixture.servicesRoot, workspaceRoot });
    const secondBody = await (await fetch(`${secondServer.url}/api/runtime/instance`)).json();
    assert.notEqual(secondBody.instance.generationId, firstGenerationId);
    assert.equal(secondBody.selection.classification, "selected");
    assert.equal(secondBody.selection.selectedGenerationId, secondBody.instance.generationId);
    assert.equal(secondBody.generations.generations.length, 2);

    const oldSelection = await createRuntimeInstanceSnapshot(
      { servicesRoot: fixture.servicesRoot, workspaceRoot, version: "0.0.0-test" },
      { generationId: firstGenerationId },
    );
    assert.equal(oldSelection.selection.classification, "stale");
    assert.equal(oldSelection.selection.selectedGenerationId, firstGenerationId);
    const cli = await execFileAsync(
      process.execPath,
      [
        path.resolve("dist", "cli.js"),
        "instance",
        "--services-root",
        fixture.servicesRoot,
        "--workspace-root",
        workspaceRoot,
        "--generation",
        firstGenerationId,
        "--json",
      ],
      { env: { ...process.env, SERVICE_LASSO_INSTANCE_REGISTRY_PATH: registryPath } },
    );
    const cliBody = JSON.parse(cli.stdout);
    assert.equal(cliBody.selection.classification, "stale");
    assert.equal(cliBody.selection.selectedGenerationId, firstGenerationId);
  } finally {
    if (firstServer) await firstServer.stop();
    if (secondServer) await secondServer.stop();
    if (previousRegistryPath === undefined) {
      delete process.env.SERVICE_LASSO_INSTANCE_REGISTRY_PATH;
    } else {
      process.env.SERVICE_LASSO_INSTANCE_REGISTRY_PATH = previousRegistryPath;
    }
    resetLifecycleState();
    await rm(fixture.tempRoot, { recursive: true, force: true });
  }
});

test("generation authority rejects a concurrent startup before process ownership publication", async () => {
  const fixture = await makeTempServicesRoot("service-lasso-generation-prelaunch-");
  const workspaceRoot = path.join(fixture.tempRoot, "workspace");
  const config = { servicesRoot: fixture.servicesRoot, workspaceRoot, version: "0.0.0-test" };

  try {
    const first = await beginRuntimeGeneration(config);
    const prelaunch = await createRuntimeInstanceSnapshot(config, { generationId: first.generationId });
    assert.equal(prelaunch.selection.classification, "unknown_owner");
    assert.equal(prelaunch.selection.reason, "generation_endpoint_not_published");
    assert.equal(prelaunch.selection.endpoint, null);
    await assert.rejects(
      () => beginRuntimeGeneration(config),
      (error) => {
        assert.equal(error.code, "runtime_generation_owner_unknown");
        assert.match(error.message, new RegExp(first.generationId));
        return true;
      },
    );
    const registry = await readRuntimeGenerationRegistry(workspaceRoot);
    assert.equal(registry.activeGenerationId, first.generationId);
    assert.equal(registry.generations.length, 1);
    await publishRuntimeGeneration(config, first.generationId, { phase: "failed" });
  } finally {
    await rm(fixture.tempRoot, { recursive: true, force: true });
  }
});

test("runtime lane discovery rejects a healthy wrong workspace and reports ambiguous candidates", async () => {
  resetLifecycleState();
  const first = await makeTempServicesRoot("service-lasso-lane-canonical-");
  const second = await makeTempServicesRoot("service-lasso-lane-worktree-");
  const firstWorkspaceRoot = path.join(first.tempRoot, "workspace");
  const secondWorkspaceRoot = path.join(second.tempRoot, "workspace");
  const registryPath = path.join(first.tempRoot, "host-registry", "instances.json");
  const previousRegistryPath = process.env.SERVICE_LASSO_INSTANCE_REGISTRY_PATH;
  process.env.SERVICE_LASSO_INSTANCE_REGISTRY_PATH = registryPath;
  let firstServer = null;
  let secondServer = null;

  try {
    await writeExecutableFixtureService(first.servicesRoot, "canonical-service");
    await writeExecutableFixtureService(second.servicesRoot, "worktree-service");
    firstServer = await startApiServer({ port: 0, servicesRoot: first.servicesRoot, workspaceRoot: firstWorkspaceRoot });
    secondServer = await startApiServer({ port: 0, servicesRoot: second.servicesRoot, workspaceRoot: secondWorkspaceRoot });
    const secondBody = await (await fetch(`${secondServer.url}/api/runtime/instance`)).json();

    const wrongLane = await createRuntimeInstanceSnapshot(
      { servicesRoot: first.servicesRoot, workspaceRoot: firstWorkspaceRoot, version: "0.0.0-test" },
      { generationId: secondBody.instance.generationId },
    );
    assert.equal(wrongLane.selection.classification, "wrong_lane");
    assert.equal(wrongLane.selection.reason, "generation_roots_do_not_match_selector");

    const hostRegistry = JSON.parse(await readFile(registryPath, "utf8"));
    const canonical = hostRegistry.instances.find((entry) => entry.apiUrl === firstServer.url);
    hostRegistry.instances.push({ ...canonical, apiUrl: "http://127.0.0.1:65534" });
    await writeFile(registryPath, `${JSON.stringify(hostRegistry, null, 2)}\n`);

    const ambiguous = await createRuntimeInstanceSnapshot({
      servicesRoot: first.servicesRoot,
      workspaceRoot: firstWorkspaceRoot,
      version: "0.0.0-test",
    });
    assert.equal(ambiguous.selection.classification, "ambiguous");
    assert.equal(ambiguous.selection.reason, "multiple_verified_generations_match_selector");
  } finally {
    if (firstServer) await firstServer.stop();
    if (secondServer) await secondServer.stop();
    if (previousRegistryPath === undefined) {
      delete process.env.SERVICE_LASSO_INSTANCE_REGISTRY_PATH;
    } else {
      process.env.SERVICE_LASSO_INSTANCE_REGISTRY_PATH = previousRegistryPath;
    }
    resetLifecycleState();
    await rm(first.tempRoot, { recursive: true, force: true });
    await rm(second.tempRoot, { recursive: true, force: true });
  }
});

test("runtime generation and host registry publication recover from interrupted primary files", async () => {
  resetLifecycleState();
  const fixture = await makeTempServicesRoot("service-lasso-generation-recovery-");
  const workspaceRoot = path.join(fixture.tempRoot, "workspace");
  const registryPath = path.join(fixture.tempRoot, "host-registry", "instances.json");
  const previousRegistryPath = process.env.SERVICE_LASSO_INSTANCE_REGISTRY_PATH;
  process.env.SERVICE_LASSO_INSTANCE_REGISTRY_PATH = registryPath;
  let apiServer = null;

  try {
    await writeExecutableFixtureService(fixture.servicesRoot, "recovery-service");
    apiServer = await startApiServer({ port: 0, servicesRoot: fixture.servicesRoot, workspaceRoot });
    const live = await (await fetch(`${apiServer.url}/api/runtime/instance`)).json();
    await refreshRuntimeInstanceLease(
      { servicesRoot: fixture.servicesRoot, workspaceRoot, version: "0.0.0-test" },
      { generationId: live.instance.generationId },
    );

    await writeFile(registryPath, "{interrupted");
    await writeFile(getRuntimeGenerationRegistryPath(workspaceRoot), "{interrupted");

    const recoveredHost = await readRuntimeInstanceRegistry();
    const recoveredGeneration = await readRuntimeGenerationRegistry(workspaceRoot);
    assert.ok(recoveredHost.instances.some((entry) => entry.generationId === live.instance.generationId));
    assert.ok(recoveredGeneration.generations.some((entry) => entry.generationId === live.instance.generationId));
  } finally {
    if (apiServer) await apiServer.stop();
    if (previousRegistryPath === undefined) {
      delete process.env.SERVICE_LASSO_INSTANCE_REGISTRY_PATH;
    } else {
      process.env.SERVICE_LASSO_INSTANCE_REGISTRY_PATH = previousRegistryPath;
    }
    resetLifecycleState();
    await rm(fixture.tempRoot, { recursive: true, force: true });
  }
});

test("runtime instance registry classifies old process entries as stale", async () => {
  resetLifecycleState();
  const { tempRoot, servicesRoot } = await makeTempServicesRoot("service-lasso-stale-instance-");
  const workspaceRoot = path.join(tempRoot, "workspace");
  const registryPath = path.join(tempRoot, "registry", "instances.json");
  const previousRegistryPath = process.env.SERVICE_LASSO_INSTANCE_REGISTRY_PATH;
  process.env.SERVICE_LASSO_INSTANCE_REGISTRY_PATH = registryPath;
  let apiServer = null;

  try {
    await writeExecutableFixtureService(servicesRoot, "active-service");
    await mkdir(path.dirname(registryPath), { recursive: true });
    await writeFile(
      registryPath,
      JSON.stringify(
        {
          version: 1,
          updatedAt: "2026-01-01T00:00:00.000Z",
          instances: [
            {
              instanceId: "sl_old",
              servicesRoot: path.join(tempRoot, "old-services"),
              workspaceRoot: path.join(tempRoot, "old-workspace"),
              pid: 999999999,
              apiPort: 19000,
              apiUrl: "http://127.0.0.1:19000",
              advertisedUrls: ["http://127.0.0.1:19000"],
              startedAt: "2026-01-01T00:00:00.000Z",
              updatedAt: "2026-01-01T00:00:00.000Z",
              version: "0.0.0-test",
              status: "active",
            },
          ],
        },
        null,
        2,
      ),
    );

    apiServer = await startApiServer({ port: 0, servicesRoot, workspaceRoot });
    const response = await fetch(apiServer.url + "/api/runtime/instance");
    const body = await response.json();
    const oldEntry = body.registry.instances.find((entry) => entry.instanceId === "sl_old");

    assert.equal(response.status, 200);
    assert.equal(body.registry.activeCount, 1);
    assert.equal(body.registry.staleCount, 1);
    assert.equal(body.registry.unknownCount, 0);
    assert.equal(oldEntry.status, "stale");
    assert.equal(oldEntry.statusReason, "process_not_running");
    assert.equal(oldEntry.staleReason, "process_not_running");
  } finally {
    if (apiServer) await apiServer.stop();
    if (previousRegistryPath === undefined) {
      delete process.env.SERVICE_LASSO_INSTANCE_REGISTRY_PATH;
    } else {
      process.env.SERVICE_LASSO_INSTANCE_REGISTRY_PATH = previousRegistryPath;
    }
    resetLifecycleState();
    await rm(tempRoot, { recursive: true, force: true });
  }
});

test("runtime instance leases classify active, expired, and refreshed records", async () => {
  resetLifecycleState();
  const { tempRoot, servicesRoot } = await makeTempServicesRoot("service-lasso-instance-lease-");
  const workspaceRoot = path.join(tempRoot, "workspace");
  const registryPath = path.join(tempRoot, "registry", "instances.json");
  const previousRegistryPath = process.env.SERVICE_LASSO_INSTANCE_REGISTRY_PATH;
  process.env.SERVICE_LASSO_INSTANCE_REGISTRY_PATH = registryPath;

  try {
    await writeExecutableFixtureService(servicesRoot, "lease-service");
    await mkdir(path.dirname(registryPath), { recursive: true });
    const now = new Date();
    const expiredHeartbeat = new Date(now.getTime() - 120_000).toISOString();
    const expiredLease = new Date(now.getTime() - 60_000).toISOString();
    const activeLease = new Date(now.getTime() + 60_000).toISOString();
    const activeWorkspaceRoot = path.join(tempRoot, "active-workspace");
    const expiredWorkspaceRoot = path.join(tempRoot, "expired-workspace");

    await writeFile(
      registryPath,
      JSON.stringify(
        {
          version: 1,
          updatedAt: now.toISOString(),
          instances: [
            {
              instanceId: "sl_active",
              generationId: "sl_active",
              servicesRoot,
              workspaceRoot: activeWorkspaceRoot,
              pid: process.pid,
              apiPort: 19001,
              apiUrl: "http://127.0.0.1:19001",
              advertisedUrls: ["http://127.0.0.1:19001"],
              startedAt: now.toISOString(),
              updatedAt: now.toISOString(),
              heartbeatAt: now.toISOString(),
              leaseExpiresAt: activeLease,
              leaseTtlMs: 45_000,
              version: "0.0.0-test",
              status: "active",
            },
            {
              instanceId: "sl_expired",
              generationId: "sl_expired",
              servicesRoot,
              workspaceRoot: expiredWorkspaceRoot,
              pid: process.pid,
              apiPort: 19002,
              apiUrl: "http://127.0.0.1:19002",
              advertisedUrls: ["http://127.0.0.1:19002"],
              startedAt: expiredHeartbeat,
              updatedAt: expiredHeartbeat,
              heartbeatAt: expiredHeartbeat,
              leaseExpiresAt: expiredLease,
              leaseTtlMs: 45_000,
              version: "0.0.0-test",
              status: "active",
            },
          ],
        },
        null,
        2,
      ),
    );
    await recordProcessOwnership(activeWorkspaceRoot, {
      ownerType: "runtime",
      ownerId: "sl_active",
      generationId: "sl_active",
      runtimeInstanceId: "sl_active",
      pid: process.pid,
      ownerRoot: servicesRoot,
      lifecycleState: "running",
      source: "runtime",
    });
    await recordProcessOwnership(expiredWorkspaceRoot, {
      ownerType: "runtime",
      ownerId: "sl_expired",
      generationId: "sl_expired",
      runtimeInstanceId: "sl_expired",
      pid: process.pid,
      ownerRoot: servicesRoot,
      lifecycleState: "running",
      source: "runtime",
    });

    const registry = await readRuntimeInstanceRegistry();
    const activeEntry = registry.instances.find((entry) => entry.instanceId === "sl_active");
    const expiredEntry = registry.instances.find((entry) => entry.instanceId === "sl_expired");

    assert.equal(registry.activeCount, 1);
    assert.equal(registry.unknownCount, 1);
    assert.equal(registry.staleCount, 0);
    assert.equal(activeEntry.status, "active");
    assert.equal(expiredEntry.status, "unknown");
    assert.equal(expiredEntry.statusReason, "lease_expired");

    const config = { servicesRoot, workspaceRoot, version: "0.0.0-test" };
    const registered = await registerRuntimeInstance(config, {
      apiPort: 19003,
      apiUrl: "http://127.0.0.1:19003",
      startedAt: expiredHeartbeat,
    });
    const refreshed = await refreshRuntimeInstanceLease(config, { now: new Date(now.getTime() + 10_000) });

    assert.equal(refreshed.instanceId, registered.instanceId);
    assert.match(registered.generationId, UUID_PATTERN);
    assert.equal(refreshed.generationId, registered.generationId);
    assert.equal(refreshed.status, "active");
    assert.equal(refreshed.statusReason, undefined);
    assert.ok(Date.parse(refreshed.heartbeatAt) > Date.parse(registered.heartbeatAt));
    assert.ok(Date.parse(refreshed.leaseExpiresAt) > Date.parse(refreshed.heartbeatAt));
  } finally {
    if (previousRegistryPath === undefined) {
      delete process.env.SERVICE_LASSO_INSTANCE_REGISTRY_PATH;
    } else {
      process.env.SERVICE_LASSO_INSTANCE_REGISTRY_PATH = previousRegistryPath;
    }
    resetLifecycleState();
    await rm(tempRoot, { recursive: true, force: true });
  }
});

test("GET /api/dependencies returns graph nodes and edges", async () => {
  resetLifecycleState();
  await clearPersistedFixtureState(servicesRoot);
  const apiServer = await startApiServer({ port: 0, servicesRoot });

  try {
    const response = await fetch(`${apiServer.url}/api/dependencies`);
    const body = await response.json();

    assert.equal(response.status, 200);
    assert.equal(body.dependencies.nodes.length, 17);
    assert.deepEqual(body.dependencies.edges, [
      { from: "@java", to: "@localcert" },
      { from: "@node", to: "@serviceadmin" },
      { from: "@localcert", to: "@traefik" },
      { from: "@nginx", to: "@traefik" },
      { from: "@node", to: "node-sample-service" },
    ]);
  } finally {
    await apiServer.stop();
    resetLifecycleState();
    await clearPersistedFixtureState(servicesRoot);
  }
});

test("GET /api/dependencies/:id/dependents returns reverse dependency lookup", async () => {
  resetLifecycleState();
  const { tempRoot, servicesRoot } = await makeTempServicesRoot("service-lasso-reverse-deps-api-");
  let apiServer = null;

  try {
    await writeExecutableFixtureService(servicesRoot, "base-service");
    await writeExecutableFixtureService(servicesRoot, "direct-a", { depend_on: ["base-service"] });
    await writeExecutableFixtureService(servicesRoot, "transitive-b", { depend_on: ["direct-a"] });
    await writeExecutableFixtureService(servicesRoot, "missing-consumer", { depend_on: ["missing-provider"] });

    apiServer = await startApiServer({ port: 0, servicesRoot });

    const response = await fetch(`${apiServer.url}/api/dependencies/base-service/dependents`);
    const body = await response.json();

    assert.equal(response.status, 200);
    assert.deepEqual(body.dependencies.target, { id: "base-service", name: "base-service", exists: true });
    assert.deepEqual(body.dependencies.summary, { total: 2, direct: 1, transitive: 1, missingTarget: false });
    assert.deepEqual(
      body.dependencies.dependents.map((dependent) => ({
        id: dependent.id,
        relation: dependent.relation,
        path: dependent.path,
      })),
      [
        { id: "direct-a", relation: "direct", path: ["base-service", "direct-a"] },
        { id: "transitive-b", relation: "transitive", path: ["base-service", "direct-a", "transitive-b"] },
      ],
    );

    const missingResponse = await fetch(`${apiServer.url}/api/dependencies/missing-provider/dependents`);
    const missingBody = await missingResponse.json();

    assert.equal(missingResponse.status, 200);
    assert.deepEqual(missingBody.dependencies.target, { id: "missing-provider", name: null, exists: false });
    assert.deepEqual(missingBody.dependencies.summary, { total: 1, direct: 1, transitive: 0, missingTarget: true });
  } finally {
    if (apiServer) await apiServer.stop();
    resetLifecycleState();
    await rm(tempRoot, { recursive: true, force: true });
  }
});

test("start sequences dependencies in order and waits for dependency readiness", async () => {
  resetLifecycleState();
  const { tempRoot, servicesRoot } = await makeTempServicesRoot("service-lasso-deps-");
  const provider = await writeExecutableFixtureService(servicesRoot, "provider-service", {
    readyFileAfterMs: 120,
    readyFileRelativePath: "./runtime/provider-ready.txt",
    captureEnvKeys: ["SERVICE_ID"],
    captureEnvFileRelativePath: "./runtime/provider-env.json",
    healthcheck: {
      type: "file",
      file: "./runtime/provider-ready.txt",
      retries: 8,
      interval: 50,
      start_period: 25,
    },
  });
  const consumer = await writeExecutableFixtureService(servicesRoot, "consumer-service", {
    captureEnvKeys: ["SERVICE_ID"],
    captureEnvFileRelativePath: "./runtime/consumer-env.json",
    depend_on: ["provider-service"],
  });

  const apiServer = await startApiServer({ port: 0, servicesRoot });

  try {
    await fetch(`${apiServer.url}/api/services/provider-service/install`, { headers: { "content-type": "application/json" }, body: JSON.stringify({ confirm: true }), method: "POST" });
    await fetch(`${apiServer.url}/api/services/provider-service/config`, { headers: { "content-type": "application/json" }, body: JSON.stringify({ confirm: true }), method: "POST" });
    await fetch(`${apiServer.url}/api/services/consumer-service/install`, { headers: { "content-type": "application/json" }, body: JSON.stringify({ confirm: true }), method: "POST" });
    await fetch(`${apiServer.url}/api/services/consumer-service/config`, { headers: { "content-type": "application/json" }, body: JSON.stringify({ confirm: true }), method: "POST" });

    const startedAt = Date.now();
    const response = await fetch(`${apiServer.url}/api/services/consumer-service/start`, { headers: { "content-type": "application/json" }, body: JSON.stringify({ confirm: true }), method: "POST" });
    const body = await response.json();
    const elapsedMs = Date.now() - startedAt;

    assert.equal(response.status, 200, JSON.stringify({
      provider: JSON.parse(lifecycleFailureDiagnostic({ httpStatus: response.status, state: getLifecycleState("provider-service") })),
      consumer: JSON.parse(lifecycleFailureDiagnostic({ httpStatus: response.status, state: getLifecycleState("consumer-service") })),
    }));
    assert.equal(body.ok, true);
    assert.equal(body.state.running, true);

    const providerEnvSnapshot = JSON.parse(
      await waitFor(async () => {
        try {
          return await readFile(path.join(provider.serviceRoot, "runtime", "provider-env.json"), "utf8");
        } catch (error) {
          if (error && typeof error === "object" && "code" in error && error.code === "ENOENT") {
            return null;
          }
          throw error;
        }
      }),
    );
    const consumerEnvSnapshot = JSON.parse(
      await waitFor(async () => {
        try {
          return await readFile(path.join(consumer.serviceRoot, "runtime", "consumer-env.json"), "utf8");
        } catch (error) {
          if (error && typeof error === "object" && "code" in error && error.code === "ENOENT") {
            return null;
          }
          throw error;
        }
      }),
    );

    assert.ok(elapsedMs >= 75);
    assert.equal(providerEnvSnapshot.SERVICE_ID, "provider-service");
    assert.equal(consumerEnvSnapshot.SERVICE_ID, "consumer-service");

    const providerDetail = await fetch(`${apiServer.url}/api/services/provider-service`);
    const providerBody = await providerDetail.json();
    assert.equal(providerBody.service.lifecycle.running, true);
    assert.equal(providerBody.service.lifecycle.lastAction, "start");
  } finally {
    await apiServer.stop();
    resetLifecycleState();
    await rm(tempRoot, { recursive: true, force: true });
  }
});

test("start does not restart dependencies that are already running", async () => {
  resetLifecycleState();
  const { tempRoot, servicesRoot } = await makeTempServicesRoot("service-lasso-deps-");
  const provider = await writeExecutableFixtureService(servicesRoot, "provider-service", {
    captureEnvKeys: ["SERVICE_ID"],
    captureEnvFileRelativePath: "./runtime/provider-env.json",
  });
  await writeExecutableFixtureService(servicesRoot, "consumer-service", {
    depend_on: ["provider-service"],
  });

  const apiServer = await startApiServer({ port: 0, servicesRoot });

  try {
    for (const action of ["install", "config", "start"]) {
      const response = await fetch(`${apiServer.url}/api/services/provider-service/${action}`, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ confirm: true }) });
      await response.json();
      assert.equal(response.status, 200, JSON.stringify({
        fixtureStage: `provider_${action}`,
        ...JSON.parse(lifecycleFailureDiagnostic({ httpStatus: response.status, state: getLifecycleState("provider-service") })),
      }));
    }
    const firstProviderDetail = await fetch(`${apiServer.url}/api/services/provider-service`);
    const firstProviderBody = await firstProviderDetail.json();

    await fetch(`${apiServer.url}/api/services/consumer-service/install`, { headers: { "content-type": "application/json" }, body: JSON.stringify({ confirm: true }), method: "POST" });
    await fetch(`${apiServer.url}/api/services/consumer-service/config`, { headers: { "content-type": "application/json" }, body: JSON.stringify({ confirm: true }), method: "POST" });
    const consumerStart = await fetch(`${apiServer.url}/api/services/consumer-service/start`, { headers: { "content-type": "application/json" }, body: JSON.stringify({ confirm: true }), method: "POST" });
    const consumerBody = await consumerStart.json();

    const secondProviderDetail = await fetch(`${apiServer.url}/api/services/provider-service`);
    const secondProviderBody = await secondProviderDetail.json();

    assert.equal(consumerStart.status, 200, JSON.stringify({
      fixtureStage: "consumer_start",
      ...JSON.parse(lifecycleFailureDiagnostic({ httpStatus: consumerStart.status, state: getLifecycleState("consumer-service") })),
    }));
    assert.equal(consumerBody.ok, true);
    assert.equal(firstProviderBody.service.lifecycle.runtime.pid, secondProviderBody.service.lifecycle.runtime.pid);
    assert.deepEqual(secondProviderBody.service.lifecycle.actionHistory, ["install", "config", "start"]);
    assert.equal(
      JSON.parse(
        await waitFor(async () => {
          try {
            return await readFile(path.join(provider.serviceRoot, "runtime", "provider-env.json"), "utf8");
          } catch (error) {
            if (error && typeof error === "object" && "code" in error && error.code === "ENOENT") {
              return null;
            }
            throw error;
          }
        }),
      ).SERVICE_ID,
      "provider-service",
    );
  } finally {
    await apiServer.stop();
    resetLifecycleState();
    await rm(tempRoot, { recursive: true, force: true });
  }
});

test("AC-4BL generation registry accepts legacy v1 documents and migrates on the next write", async () => {
  resetLifecycleState();
  const fixture = await makeTempServicesRoot("service-lasso-880-generation-v1-");
  const workspaceRoot = path.join(fixture.tempRoot, "workspace");
  const previousRegistryPath = process.env.SERVICE_LASSO_INSTANCE_REGISTRY_PATH;
  process.env.SERVICE_LASSO_INSTANCE_REGISTRY_PATH = path.join(fixture.tempRoot, "host-registry", "instances.json");

  try {
    const generationPath = getRuntimeGenerationRegistryPath(workspaceRoot);
    await mkdir(path.dirname(generationPath), { recursive: true });
    const generationId = "123e4567-e89b-42d3-a456-426614174000";
    const legacyGenerations = Array.from({ length: 700 }, (_entry, index) => ({
      generationId: index === 0 || index === 699
        ? generationId
        : `00000000-0000-4000-8000-${index.toString(16).padStart(12, "0")}`,
      instanceId: "sl_legacy",
      servicesRoot: fixture.servicesRoot,
      workspaceRoot,
      runtimeRoot: path.resolve("."),
      pid: 1,
      phase: "stopped",
      startedAt: new Date(Date.UTC(2026, 7, 31, 0, 0, index)).toISOString(),
      updatedAt: new Date(Date.UTC(2026, 7, 31, 0, 0, index)).toISOString(),
      finishedAt: new Date(Date.UTC(2026, 7, 31, 0, 0, index + 1)).toISOString(),
      allocationRevision: null,
      endpoints: [],
      source: { branch: `legacy-${index}-${"x".repeat(160)}`, commit: null },
    }));
    await writeFile(
      generationPath,
      `${JSON.stringify({
        version: 1,
        updatedAt: "2026-08-31T00:00:00.000Z",
        activeGenerationId: null,
        generations: legacyGenerations,
      }, null, 2)}\n`,
      "utf8",
    );

    const beforeWrite = await readRuntimeGenerationRegistry(workspaceRoot);
    assert.equal(Buffer.byteLength(await readFile(generationPath, "utf8")) > 256 * 1024, true);
    assert.equal(beforeWrite.generations.length, 256);
    assert.equal(beforeWrite.generations.some((entry) => entry.generationId === generationId), true);
    const stillLegacy = JSON.parse(await readFile(generationPath, "utf8"));
    assert.equal(stillLegacy.version, 1);

    await beginRuntimeGeneration({
      servicesRoot: fixture.servicesRoot,
      workspaceRoot,
      version: "0.0.0-test",
    });
    const migrated = JSON.parse(await readFile(generationPath, "utf8"));
    assert.equal(migrated.schemaVersion, "service-lasso.runtime-generation.v2");
    assert.equal(migrated.version, 2);
    assert.equal(migrated.generations.length, 256);
    assert.equal(migrated.generations.some((entry) => entry.generationId === generationId), true);
    assert.equal(migrated.generations.some((entry) => entry.generationId === migrated.activeGenerationId), true);
    const backup = JSON.parse(await readFile(`${generationPath}.v1.bak`, "utf8"));
    assert.equal(backup.version, 1);
    assert.equal(backup.generations.length, 700);

    await writeFile(
      generationPath,
      `${JSON.stringify({ ...migrated, padding: "x".repeat(300 * 1024) })}\n`,
      "utf8",
    );
    await assert.rejects(
      () => readRuntimeGenerationRegistry(workspaceRoot),
      (error) => error?.code === "oversized" && error?.kind === "runtime-generation",
    );
  } finally {
    if (previousRegistryPath === undefined) {
      delete process.env.SERVICE_LASSO_INSTANCE_REGISTRY_PATH;
    } else {
      process.env.SERVICE_LASSO_INSTANCE_REGISTRY_PATH = previousRegistryPath;
    }
    resetLifecycleState();
    await rm(fixture.tempRoot, { recursive: true, force: true });
  }
});
