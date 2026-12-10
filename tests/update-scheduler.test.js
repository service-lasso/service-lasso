import test from "node:test";
import assert from "node:assert/strict";
import os from "node:os";
import path from "node:path";
import { createServer } from "node:http";
import { mkdtemp, mkdir, rm, writeFile } from "node:fs/promises";
import { ZipArchive } from "./helpers/zip-fixture.mjs";
import { discoverServices } from "../dist/runtime/discovery/discoverServices.js";
import { createServiceRegistry } from "../dist/runtime/manager/DependencyGraph.js";
import { readStoredState } from "../dist/runtime/state/readState.js";
import { startApiServer } from "../dist/server/index.js";
import { createRuntimeUpdateScheduler } from "../dist/runtime/updates/scheduler.js";
import { getLifecycleState, markServiceDetached, resetLifecycleState, setLifecycleState } from "../dist/runtime/lifecycle/store.js";
import { installServiceUpdateCandidate } from "../dist/runtime/updates/actions.js";
import { stopAllManagedProcesses } from "../dist/runtime/execution/supervisor.js";
import { readAuditEvents } from "../dist/runtime/audit/store.js";

async function makeTempServicesRoot() {
  const root = await mkdtemp(path.join(os.tmpdir(), "service-lasso-update-scheduler-"));
  const servicesRoot = path.join(root, "services");
  await mkdir(servicesRoot, { recursive: true });
  return { root, servicesRoot };
}

async function writeManifest(servicesRoot, serviceId, body) {
  const serviceRoot = path.join(servicesRoot, serviceId);
  await mkdir(serviceRoot, { recursive: true });
  await writeFile(path.join(serviceRoot, "service.json"), JSON.stringify(body, null, 2));
  return serviceRoot;
}

async function writeInstalledArtifact(serviceRoot, tag = "2026.4.20-old") {
  const stateRoot = path.join(serviceRoot, ".state");
  await mkdir(stateRoot, { recursive: true });
  await writeFile(
    path.join(stateRoot, "install.json"),
    JSON.stringify(
      {
        installed: true,
        artifact: {
          sourceType: "github-release",
          repo: "service-lasso/update-fixture",
          tag,
          assetName: "update-fixture.zip",
        },
      },
      null,
      2,
    ),
  );
}

function createZipWithRuntimeScript() {
  const zip = new ZipArchive();
  zip.addFile("runtime/update-fixture.mjs", Buffer.from('console.log("updated");\nsetInterval(() => {}, 1000);\n', "utf8"));
  return zip.toBuffer();
}

async function startFakeGitHubReleaseServer(options = {}) {
  let releaseRequests = 0;
  let downloadRequests = 0;
  const delayMs = options.delayMs ?? 0;
  const releaseTag = options.releaseTag ?? "2026.4.24-new";
  const assetName = "update-fixture.zip";
  const server = createServer(async (request, response) => {
    if (delayMs > 0) {
      await new Promise((resolve) => setTimeout(resolve, delayMs));
    }

    if (!request.url) {
      response.statusCode = 404;
      response.end();
      return;
    }

    const url = new URL(request.url, "http://127.0.0.1");
    if (url.pathname === "/repos/service-lasso/update-fixture/releases/latest") {
      releaseRequests += 1;
      const baseUrl = `http://127.0.0.1:${server.address().port}`;
      response.setHeader("content-type", "application/json; charset=utf-8");
      response.end(JSON.stringify({
        tag_name: releaseTag,
        name: releaseTag,
        html_url: `${baseUrl}/releases/${releaseTag}`,
        published_at: "2026-04-24T00:00:00Z",
        assets: [
          {
            name: assetName,
            browser_download_url: `${baseUrl}/downloads/${assetName}`,
          },
        ],
      }));
      return;
    }

    if (url.pathname === `/downloads/${assetName}`) {
      downloadRequests += 1;
      response.statusCode = 200;
      response.end(createZipWithRuntimeScript());
      return;
    }

    response.statusCode = 404;
    response.end();
  });

  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  return {
    baseUrl: `http://127.0.0.1:${server.address().port}`,
    getReleaseRequests: () => releaseRequests,
    getDownloadRequests: () => downloadRequests,
    stop: async () => {
      await new Promise((resolve) => server.close(resolve));
    },
  };
}

function createUpdateManifest(releaseServer, updates) {
  return {
    id: "update-fixture",
    name: "Update Fixture",
    description: "Release-backed service used for update scheduler tests.",
    version: "2026.4.20-old",
    artifact: {
      kind: "archive",
      source: {
        type: "github-release",
        repo: "service-lasso/update-fixture",
        tag: "2026.4.20-old",
        api_base_url: releaseServer.baseUrl,
      },
      platforms: {
        default: {
          assetName: "update-fixture.zip",
          archiveType: "zip",
          command: "node",
          args: ["runtime/update-fixture.mjs"],
        },
      },
    },
    updates,
  };
}

async function prepareRegistry(servicesRoot) {
  const discovered = await discoverServices(servicesRoot);
  return createServiceRegistry(discovered);
}

test("update scheduler skips disabled services without release calls", async () => {
  const { root, servicesRoot } = await makeTempServicesRoot();
  const releaseServer = await startFakeGitHubReleaseServer();

  try {
    await writeManifest(servicesRoot, "update-fixture", createUpdateManifest(releaseServer, {
      mode: "disabled",
      track: "pinned",
      pinnedVersion: "1.0.0",
    }));
    const registry = await prepareRegistry(servicesRoot);
    const scheduler = createRuntimeUpdateScheduler({
      registry,
      logger: { log: () => undefined, warn: () => undefined },
    });

    const events = await scheduler.runOnce({ force: true });

    assert.equal(events[0].action, "skip");
    assert.equal(events[0].reason, "updates_disabled");
    assert.equal(releaseServer.getReleaseRequests(), 0);
  } finally {
    await releaseServer.stop();
    await rm(root, { recursive: true, force: true });
  }
});

test("update scheduler ignores a detached registration in the boot registry", async () => {
  resetLifecycleState();
  const { root, servicesRoot } = await makeTempServicesRoot();
  const releaseServer = await startFakeGitHubReleaseServer();

  try {
    const serviceRoot = await writeManifest(servicesRoot, "update-fixture", createUpdateManifest(releaseServer, {
      mode: "notify",
      track: "latest",
      checkIntervalSeconds: 60,
    }));
    await writeInstalledArtifact(serviceRoot);
    const registry = await prepareRegistry(servicesRoot);
    markServiceDetached(serviceRoot);
    const scheduler = createRuntimeUpdateScheduler({
      registry,
      logger: { log: () => undefined, warn: () => undefined },
    });

    const events = await scheduler.runOnce({ force: true });

    assert.deepEqual(events, []);
    assert.equal(releaseServer.getReleaseRequests(), 0, "detached registration must never be checked");
  } finally {
    resetLifecycleState();
    await releaseServer.stop();
    await rm(root, { recursive: true, force: true });
  }
});

test("update scheduler notify mode records available updates and respects interval", async () => {
  const { root, servicesRoot } = await makeTempServicesRoot();
  const releaseServer = await startFakeGitHubReleaseServer();

  try {
    const serviceRoot = await writeManifest(servicesRoot, "update-fixture", createUpdateManifest(releaseServer, {
      mode: "notify",
      track: "latest",
      checkIntervalSeconds: 60,
    }));
    await writeInstalledArtifact(serviceRoot);
    const registry = await prepareRegistry(servicesRoot);
    const scheduler = createRuntimeUpdateScheduler({
      registry,
      logger: { log: () => undefined, warn: () => undefined },
    });

    const first = await scheduler.runOnce();
    const second = await scheduler.runOnce();
    const stored = await readStoredState(serviceRoot);

    assert.equal(first[0].action, "check");
    assert.equal(first[0].reason, "update_available");
    assert.equal(second[0].action, "skip");
    assert.equal(second[0].reason, "interval_not_elapsed");
    assert.equal(stored.updates.state, "available");
  } finally {
    await releaseServer.stop();
    await rm(root, { recursive: true, force: true });
  }
});

test("update scheduler download mode downloads candidates", async () => {
  const { root, servicesRoot } = await makeTempServicesRoot();
  const releaseServer = await startFakeGitHubReleaseServer();

  try {
    const serviceRoot = await writeManifest(servicesRoot, "update-fixture", createUpdateManifest(releaseServer, {
      mode: "download",
      track: "latest",
    }));
    await writeInstalledArtifact(serviceRoot);
    const registry = await prepareRegistry(servicesRoot);
    const scheduler = createRuntimeUpdateScheduler({
      registry,
      logger: { log: () => undefined, warn: () => undefined },
    });

    const events = await scheduler.runOnce({ force: true });
    const stored = await readStoredState(serviceRoot);

    assert.equal(events[0].action, "download");
    assert.equal(events[0].reason, "downloaded");
    assert.equal(stored.updates.state, "downloadedCandidate");
    assert.equal(releaseServer.getDownloadRequests(), 1);
  } finally {
    await releaseServer.stop();
    await rm(root, { recursive: true, force: true });
  }
});

test("update scheduler install mode installs candidates", async () => {
  resetLifecycleState();
  const { root, servicesRoot } = await makeTempServicesRoot();
  const releaseServer = await startFakeGitHubReleaseServer();

  try {
    const serviceRoot = await writeManifest(servicesRoot, "update-fixture", createUpdateManifest(releaseServer, {
      mode: "install",
      track: "latest",
      installWindow: {
        start: "00:00",
        end: "23:59",
      },
      runningService: "restart",
    }));
    await writeInstalledArtifact(serviceRoot);
    const registry = await prepareRegistry(servicesRoot);
    const scheduler = createRuntimeUpdateScheduler({
      registry,
      logger: { log: () => undefined, warn: () => undefined },
    });

    const events = await scheduler.runOnce({ force: true });
    const stored = await readStoredState(serviceRoot);

    assert.equal(events[0].action, "install");
    assert.equal(events[0].reason, "installed");
    assert.equal(stored.install.artifact.tag, "2026.4.24-new");
    assert.equal(stored.updates.state, "installed");
  } finally {
    resetLifecycleState();
    await releaseServer.stop();
    await rm(root, { recursive: true, force: true });
  }
});

test("update install defers outside maintenance window before downloading", async () => {
  resetLifecycleState();
  const { root, servicesRoot } = await makeTempServicesRoot();
  const releaseServer = await startFakeGitHubReleaseServer();

  try {
    const serviceRoot = await writeManifest(servicesRoot, "update-fixture", createUpdateManifest(releaseServer, {
      mode: "install",
      track: "latest",
      installWindow: {
        days: ["tue"],
        start: "02:00",
        end: "03:00",
        timezone: "UTC",
      },
      runningService: "restart",
    }));
    await writeInstalledArtifact(serviceRoot);
    const registry = await prepareRegistry(servicesRoot);
    const scheduler = createRuntimeUpdateScheduler({
      registry,
      logger: { log: () => undefined, warn: () => undefined },
      now: () => new Date("2026-04-20T01:00:00Z"),
    });

    const events = await scheduler.runOnce({ force: true });
    const stored = await readStoredState(serviceRoot);

    assert.equal(events[0].action, "skip");
    assert.equal(events[0].reason, "install_deferred");
    assert.equal(stored.updates.state, "installDeferred");
    assert.match(stored.updates.installDeferred.reason, /outside updates\.installWindow/);
    assert.ok(stored.updates.installDeferred.nextEligibleAt);
    assert.equal(releaseServer.getDownloadRequests(), 0);
  } finally {
    resetLifecycleState();
    await releaseServer.stop();
    await rm(root, { recursive: true, force: true });
  }
});

test("update install defers when running service policy requires stopped service", async () => {
  resetLifecycleState();
  const { root, servicesRoot } = await makeTempServicesRoot();
  const releaseServer = await startFakeGitHubReleaseServer();

  try {
    const serviceRoot = await writeManifest(servicesRoot, "update-fixture", createUpdateManifest(releaseServer, {
      mode: "install",
      track: "latest",
      installWindow: {
        start: "00:00",
        end: "00:00",
        timezone: "UTC",
      },
      runningService: "require-stopped",
    }));
    await writeInstalledArtifact(serviceRoot);
    const registry = await prepareRegistry(servicesRoot);
    const service = registry.getById("update-fixture");
    setLifecycleState("update-fixture", {
      ...getLifecycleState("update-fixture"),
      installed: true,
      configured: true,
      running: true,
    });

    await assert.rejects(
      () => installServiceUpdateCandidate(service, {
        registry,
        now: () => new Date("2026-04-20T01:00:00Z"),
      }),
      /blocked because the service is running/,
    );
    const stored = await readStoredState(serviceRoot);

    assert.equal(stored.updates.state, "installDeferred");
    assert.match(stored.updates.installDeferred.reason, /require-stopped/);
    assert.equal(releaseServer.getDownloadRequests(), 0);
  } finally {
    resetLifecycleState();
    await releaseServer.stop();
    await rm(root, { recursive: true, force: true });
  }
});

test("update install can stop and restart a running service when policy allows", async () => {
  resetLifecycleState();
  const { root, servicesRoot } = await makeTempServicesRoot();
  const releaseServer = await startFakeGitHubReleaseServer();

  try {
    const serviceRoot = await writeManifest(servicesRoot, "update-fixture", createUpdateManifest(releaseServer, {
      mode: "install",
      track: "latest",
      installWindow: {
        start: "00:00",
        end: "00:00",
        timezone: "UTC",
      },
      runningService: "restart",
    }));
    await writeInstalledArtifact(serviceRoot);
    const registry = await prepareRegistry(servicesRoot);
    const service = registry.getById("update-fixture");
    setLifecycleState("update-fixture", {
      ...getLifecycleState("update-fixture"),
      installed: true,
      configured: true,
      running: true,
    });

    const result = await installServiceUpdateCandidate(service, {
      registry,
      now: () => new Date("2026-04-20T01:00:00Z"),
    });
    const stored = await readStoredState(serviceRoot);

    assert.equal(result.stoppedForInstall, true);
    assert.equal(result.restartedAfterInstall, true);
    assert.equal(result.state.running, true);
    assert.equal(stored.install.artifact.tag, "2026.4.24-new");
    assert.equal(stored.updates.state, "installed");
  } finally {
    await stopAllManagedProcesses();
    resetLifecycleState();
    await releaseServer.stop();
    await rm(root, { recursive: true, force: true });
  }
});

test("update scheduler suppresses duplicate in-flight work", async () => {
  const { root, servicesRoot } = await makeTempServicesRoot();
  const releaseServer = await startFakeGitHubReleaseServer({ delayMs: 100 });

  try {
    const serviceRoot = await writeManifest(servicesRoot, "update-fixture", createUpdateManifest(releaseServer, {
      mode: "notify",
      track: "latest",
    }));
    await writeInstalledArtifact(serviceRoot);
    const registry = await prepareRegistry(servicesRoot);
    const scheduler = createRuntimeUpdateScheduler({
      registry,
      logger: { log: () => undefined, warn: () => undefined },
    });

    const [first, second] = await Promise.all([
      scheduler.runOnce({ force: true }),
      scheduler.runOnce({ force: true }),
    ]);

    assert.equal(first[0].reason, "update_available");
    assert.equal(second[0].reason, "in_flight");
  } finally {
    await releaseServer.stop();
    await rm(root, { recursive: true, force: true });
  }
});

test("API server can start and stop the opt-in update scheduler cleanly", async () => {
  const { root, servicesRoot } = await makeTempServicesRoot();
  const apiServer = await startApiServer({
    port: 0,
    servicesRoot,
    updateScheduler: true,
    updateSchedulerIntervalMs: 10,
  });

  try {
    assert.ok(apiServer.updateScheduler);
  } finally {
    await apiServer.stop();
    await rm(root, { recursive: true, force: true });
  }
});

test("update scheduler denies ungranted and unconfirmed install without mutation", async () => {
  resetLifecycleState();
  const { root, servicesRoot } = await makeTempServicesRoot();
  const releaseServer = await startFakeGitHubReleaseServer();

  try {
    const serviceRoot = await writeManifest(servicesRoot, "update-fixture", createUpdateManifest(releaseServer, {
      mode: "install",
      track: "latest",
      installWindow: {
        start: "00:00",
        end: "23:59",
      },
      runningService: "restart",
    }));
    await writeInstalledArtifact(serviceRoot);
    const registry = await prepareRegistry(servicesRoot);

    const denied = createRuntimeUpdateScheduler({
      registry,
      logger: { log: () => undefined, warn: () => undefined },
      permission: {
        actor: { type: "system", id: "runtime-update-scheduler", permissions: [] },
      },
    });
    const deniedEvents = await denied.runOnce({ force: true });
    assert.equal(deniedEvents[0].action, "skip");
    assert.equal(deniedEvents[0].reason, "action_failed");
    assert.equal(releaseServer.getDownloadRequests(), 0);
    assert.equal((await readStoredState(serviceRoot)).install.artifact.tag, "2026.4.20-old");

    const unconfirmed = createRuntimeUpdateScheduler({
      registry,
      logger: { log: () => undefined, warn: () => undefined },
      permission: { confirmed: false },
    });
    const unconfirmedEvents = await unconfirmed.runOnce({ force: true });
    assert.equal(unconfirmedEvents[0].action, "skip");
    assert.equal(unconfirmedEvents[0].reason, "action_failed");
    assert.equal(releaseServer.getDownloadRequests(), 0);

    const audit = await readAuditEvents({ serviceRoots: [serviceRoot] });
    const decisions = audit.events.filter((event) => event.action === "permission.decision");
    assert.ok(
      decisions.some(
        (event) =>
          event.actor === "runtime-update-scheduler"
          && event.reason === "permission_not_granted"
          && event.source === "runtime-system",
      ),
    );
    assert.ok(
      decisions.some(
        (event) =>
          event.actor === "runtime-update-scheduler"
          && event.reason === "confirmation_required"
          && event.source === "runtime-system",
      ),
    );
    assert.equal(audit.rawMaterialReturned, false);
  } finally {
    resetLifecycleState();
    await releaseServer.stop();
    await rm(root, { recursive: true, force: true });
  }
});
