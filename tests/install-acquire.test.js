import test from "node:test";
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import os from "node:os";
import path from "node:path";
import { mkdtemp, mkdir, readFile, writeFile, rm } from "node:fs/promises";
import { createServer } from "node:http";
import { ZipArchive } from "./helpers/zip-fixture.mjs";
import { makeCanonicalTempDir } from "./test-helpers.js";
import { startApiServer } from "../dist/server/index.js";
import { resetLifecycleState } from "../dist/runtime/lifecycle/store.js";
import { readStoredState } from "../dist/runtime/state/readState.js";

async function makeTempServicesRoot() {
  const root = await makeCanonicalTempDir("service-lasso-acquire-");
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

function createZipWithRuntimeScript() {
  const zip = new ZipArchive();
  zip.addFile(
    "runtime/downloaded-service.mjs",
    Buffer.from([
      'const heartbeat = setInterval(() => {}, 1000);',
      'process.on("SIGTERM", () => { clearInterval(heartbeat); process.exit(0); });',
      'console.log("downloaded-service-started");',
    ].join("\n"), "utf8"),
  );
  return zip.toBuffer();
}

function createZipWithObservableRuntimeScript() {
  const zip = new ZipArchive();
  zip.addFile(
    "runtime/downloaded-service.mjs",
    Buffer.from([
      'import { writeFileSync } from "node:fs";',
      'import path from "node:path";',
      'writeFileSync(path.join(process.cwd(), "artifact-cwd.txt"), process.cwd());',
      'const heartbeat = setInterval(() => {}, 1000);',
      'process.on("SIGTERM", () => { clearInterval(heartbeat); process.exit(0); });',
      'console.log("observable-artifact-started");',
    ].join("\n"), "utf8"),
  );
  return zip.toBuffer();
}

async function waitFor(readinessCheck, timeoutMs = 2_000) {
  const deadline = Date.now() + timeoutMs;
  let lastError = null;

  while (Date.now() < deadline) {
    try {
      const result = await readinessCheck();
      if (result) {
        return result;
      }
    } catch (error) {
      lastError = error;
    }

    await new Promise((resolve) => setTimeout(resolve, 50));
  }

  throw lastError ?? new Error(`Condition not met within ${timeoutMs}ms`);
}

async function startFakeGitHubReleaseServer(assetName, assetBytes, options = {}) {
  let requestCount = 0;
  const releaseAssetName = options.releaseAssetName ?? assetName;
  const releaseStatus = options.releaseStatus ?? 200;
  const releaseHeaders = options.releaseHeaders ?? {};
  const downloadStatuses = options.downloadStatuses ?? [options.downloadStatus ?? 200];
  const checksumAssetName = options.checksumAssetName;
  const checksumAssetBytes = options.checksumAssetBytes;
  const server = createServer((request, response) => {
    if (!request.url) {
      response.statusCode = 404;
      response.end();
      return;
    }

    const url = new URL(request.url, "http://127.0.0.1");

    if (url.pathname === "/repos/service-lasso/acquire-fixture/releases/latest") {
      const baseUrl = `http://127.0.0.1:${server.address().port}`;
      response.setHeader("content-type", "application/json; charset=utf-8");
      for (const [name, value] of Object.entries(releaseHeaders)) response.setHeader(name, value);
      response.statusCode = releaseStatus;
      if (releaseStatus !== 200) {
        response.end(JSON.stringify({ message: "release metadata unavailable" }));
        return;
      }
      response.end(JSON.stringify({
        tag_name: "2026.4.23-fixture",
        assets: [
          {
            name: releaseAssetName,
            browser_download_url: `${baseUrl}/downloads/${releaseAssetName}`,
          },
          ...(checksumAssetName
            ? [{
                name: checksumAssetName,
                browser_download_url: `${baseUrl}/downloads/${checksumAssetName}`,
              }]
            : []),
        ],
      }));
      return;
    }

    if (url.pathname === `/downloads/${assetName}`) {
      requestCount += 1;
      response.statusCode = downloadStatuses[Math.min(requestCount - 1, downloadStatuses.length - 1)];
      response.end(assetBytes);
      return;
    }

    if (checksumAssetName && url.pathname === `/downloads/${checksumAssetName}`) {
      response.end(checksumAssetBytes);
      return;
    }

    response.statusCode = 404;
    response.end();
  });

  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  return {
    server,
    baseUrl: `http://127.0.0.1:${server.address().port}`,
    getRequestCount: () => requestCount,
    stop: async () => {
      await new Promise((resolve) => server.close(resolve));
    },
  };
}

async function postJson(url, body) {
  const response = await fetch(url, {
    method: "POST",
    ...(body === undefined
      ? {}
      : {
          headers: { "content-type": "application/json" },
          body: JSON.stringify(body),
        }),
  });
  return {
    status: response.status,
    body: await response.json(),
  };
}

function createReleaseBackedManifest(releaseServer, assetName, description = "Service installed from manifest-owned release metadata.") {
  return {
    id: "downloaded-service",
    name: "Downloaded Service",
    description,
    artifact: {
      kind: "archive",
      source: {
        type: "github-release",
        repo: "service-lasso/acquire-fixture",
        channel: "latest",
        api_base_url: releaseServer.baseUrl,
      },
      platforms: {
        default: {
          assetName,
          archiveType: "zip",
          command: process.execPath,
          args: ["./runtime/downloaded-service.mjs"],
        },
      },
    },
    healthcheck: {
      type: "process",
    },
  };
}

function sha256(bytes) {
  return createHash("sha256").update(bytes).digest("hex");
}

test("install can acquire and unpack a manifest-owned release artifact without starting the service", async () => {
  resetLifecycleState();
  const { root, servicesRoot } = await makeTempServicesRoot();
  const assetName = "downloaded-service.zip";
  const releaseServer = await startFakeGitHubReleaseServer(assetName, createZipWithRuntimeScript());
  const serviceRoot = await writeManifest(servicesRoot, "downloaded-service", createReleaseBackedManifest(releaseServer, assetName));
  const apiServer = await startApiServer({ port: 0, servicesRoot });

  try {
    const install = await postJson(`${apiServer.url}/api/services/downloaded-service/install`, { confirm: true });
    const stored = await readStoredState(serviceRoot);
    const extractedScript = path.join(serviceRoot, ".state", "extracted", "current", "runtime", "downloaded-service.mjs");

    assert.equal(install.status, 200);
    assert.equal(install.body.state.installed, true);
    assert.equal(install.body.state.running, false);
    assert.equal(install.body.state.installArtifacts.artifact.sourceType, "github-release");
    assert.equal(install.body.state.installArtifacts.artifact.repo, "service-lasso/acquire-fixture");
    assert.equal(install.body.state.installArtifacts.artifact.assetName, assetName);
    assert.equal(typeof install.body.state.installArtifacts.artifact.archivePath, "string");
    assert.equal(typeof install.body.state.installArtifacts.artifact.extractedPath, "string");
    await writeFile(path.join(serviceRoot, ".state", "assertion.touch"), "ok");
    assert.equal(typeof stored.install?.artifact?.archivePath, "string");
    assert.equal(typeof stored.install?.artifact?.extractedPath, "string");
    const scriptStat = await import("node:fs/promises").then(({ stat }) => stat(extractedScript));
    assert.equal(scriptStat.isFile(), true);
  } finally {
    await apiServer.stop();
    await releaseServer.stop();
    resetLifecycleState();
    await rm(root, { recursive: true, force: true });
  }
});

test("install verifies and records a manifest-declared artifact checksum before extraction", async () => {
  resetLifecycleState();
  const { root, servicesRoot } = await makeTempServicesRoot();
  const assetName = "downloaded-service.zip";
  const archiveBytes = createZipWithRuntimeScript();
  const releaseServer = await startFakeGitHubReleaseServer(assetName, archiveBytes);
  const manifest = createReleaseBackedManifest(releaseServer, assetName);
  manifest.artifact.platforms.default.checksum = {
    algorithm: "sha256",
    value: sha256(archiveBytes),
  };
  const serviceRoot = await writeManifest(servicesRoot, "downloaded-service", manifest);
  const apiServer = await startApiServer({ port: 0, servicesRoot });

  try {
    const install = await postJson(`${apiServer.url}/api/services/downloaded-service/install`, { confirm: true });
    const stored = await readStoredState(serviceRoot);

    assert.equal(install.status, 200);
    assert.equal(stored.install?.artifact?.checksum?.algorithm, "sha256");
    assert.equal(stored.install?.artifact?.checksum?.source, "manifest");
    assert.equal(stored.install?.artifact?.checksum?.assetName, assetName);
    assert.equal(stored.install?.artifact?.checksum?.expected, sha256(archiveBytes));
    assert.equal(stored.install?.artifact?.checksum?.actual, sha256(archiveBytes));
  } finally {
    await apiServer.stop();
    await releaseServer.stop();
    resetLifecycleState();
    await rm(root, { recursive: true, force: true });
  }
});

test("install verifies a release SHA256SUMS asset before extraction", async () => {
  resetLifecycleState();
  const { root, servicesRoot } = await makeTempServicesRoot();
  const assetName = "downloaded-service.zip";
  const archiveBytes = createZipWithRuntimeScript();
  const checksumAssetName = "SHA256SUMS.txt";
  const releaseServer = await startFakeGitHubReleaseServer(assetName, archiveBytes, {
    checksumAssetName,
    checksumAssetBytes: Buffer.from(`${sha256(archiveBytes)}  ${assetName}\n`, "utf8"),
  });
  const manifest = createReleaseBackedManifest(releaseServer, assetName);
  manifest.artifact.platforms.default.checksum = {
    algorithm: "sha256",
    assetName: checksumAssetName,
  };
  const serviceRoot = await writeManifest(servicesRoot, "downloaded-service", manifest);
  const apiServer = await startApiServer({ port: 0, servicesRoot });

  try {
    const install = await postJson(`${apiServer.url}/api/services/downloaded-service/install`, { confirm: true });
    const stored = await readStoredState(serviceRoot);

    assert.equal(install.status, 200);
    assert.equal(stored.install?.artifact?.checksum?.source, "release-asset");
    assert.equal(stored.install?.artifact?.checksum?.checksumAssetName, checksumAssetName);
    assert.equal(stored.install?.artifact?.checksum?.actual, sha256(archiveBytes));
  } finally {
    await apiServer.stop();
    await releaseServer.stop();
    resetLifecycleState();
    await rm(root, { recursive: true, force: true });
  }
});

test("install fails before state mutation when the artifact checksum mismatches", async () => {
  resetLifecycleState();
  const { root, servicesRoot } = await makeTempServicesRoot();
  const assetName = "downloaded-service.zip";
  const archiveBytes = createZipWithRuntimeScript();
  const releaseServer = await startFakeGitHubReleaseServer(assetName, archiveBytes);
  const manifest = createReleaseBackedManifest(releaseServer, assetName);
  manifest.artifact.platforms.default.checksum = {
    algorithm: "sha256",
    value: "0".repeat(64),
  };
  const serviceRoot = await writeManifest(servicesRoot, "downloaded-service", manifest);
  const apiServer = await startApiServer({ port: 0, servicesRoot });

  try {
    const install = await postJson(`${apiServer.url}/api/services/downloaded-service/install`, { confirm: true });
    const stored = await readStoredState(serviceRoot);

    assert.equal(install.status, 500);
    assert.match(install.body.message, /Checksum mismatch/);
    assert.equal(stored.install, null);
  } finally {
    await apiServer.stop();
    await releaseServer.stop();
    resetLifecycleState();
    await rm(root, { recursive: true, force: true });
  }
});

test("install fails before state mutation when the release checksum asset is missing or malformed", async () => {
  resetLifecycleState();
  const { root, servicesRoot } = await makeTempServicesRoot();
  const assetName = "downloaded-service.zip";
  const archiveBytes = createZipWithRuntimeScript();
  const checksumAssetName = "SHA256SUMS.txt";
  const releaseServer = await startFakeGitHubReleaseServer(assetName, archiveBytes, {
    checksumAssetName,
    checksumAssetBytes: Buffer.from("not a checksum file\n", "utf8"),
  });
  const manifest = createReleaseBackedManifest(releaseServer, assetName);
  manifest.artifact.platforms.default.checksum = {
    algorithm: "sha256",
    assetName: checksumAssetName,
  };
  const serviceRoot = await writeManifest(servicesRoot, "downloaded-service", manifest);
  const apiServer = await startApiServer({ port: 0, servicesRoot });

  try {
    const install = await postJson(`${apiServer.url}/api/services/downloaded-service/install`, { confirm: true });
    const stored = await readStoredState(serviceRoot);

    assert.equal(install.status, 500);
    assert.match(install.body.message, /Malformed checksum asset/);
    assert.equal(stored.install, null);
  } finally {
    await apiServer.stop();
    await releaseServer.stop();
    resetLifecycleState();
    await rm(root, { recursive: true, force: true });
  }
});

test("install fails before state mutation when the release checksum asset is missing", async () => {
  resetLifecycleState();
  const { root, servicesRoot } = await makeTempServicesRoot();
  const assetName = "downloaded-service.zip";
  const archiveBytes = createZipWithRuntimeScript();
  const checksumAssetName = "SHA256SUMS.txt";
  const releaseServer = await startFakeGitHubReleaseServer(assetName, archiveBytes);
  const manifest = createReleaseBackedManifest(releaseServer, assetName);
  manifest.artifact.platforms.default.checksum = {
    algorithm: "sha256",
    assetName: checksumAssetName,
  };
  const serviceRoot = await writeManifest(servicesRoot, "downloaded-service", manifest);
  const apiServer = await startApiServer({ port: 0, servicesRoot });

  try {
    const install = await postJson(`${apiServer.url}/api/services/downloaded-service/install`, { confirm: true });
    const stored = await readStoredState(serviceRoot);

    assert.equal(install.status, 500);
    assert.match(install.body.message, /did not contain checksum asset/);
    assert.equal(stored.install, null);
  } finally {
    await apiServer.stop();
    await releaseServer.stop();
    resetLifecycleState();
    await rm(root, { recursive: true, force: true });
  }
});

test("start can use the installed artifact command when the manifest has no checked-in executable", async () => {
  resetLifecycleState();
  const { root, servicesRoot } = await makeTempServicesRoot();
  const assetName = "downloaded-service.zip";
  const releaseServer = await startFakeGitHubReleaseServer(assetName, createZipWithRuntimeScript());
  await writeManifest(
    servicesRoot,
    "downloaded-service",
    createReleaseBackedManifest(releaseServer, assetName, "Service started from an installed artifact command."),
  );
  const apiServer = await startApiServer({ port: 0, servicesRoot });

  try {
    await postJson(`${apiServer.url}/api/services/downloaded-service/install`, { confirm: true });
    const config = await postJson(`${apiServer.url}/api/services/downloaded-service/config`, { confirm: true });
    const start = await postJson(`${apiServer.url}/api/services/downloaded-service/start`, { confirm: true });
    const stop = await postJson(`${apiServer.url}/api/services/downloaded-service/stop`, { confirm: true });

    assert.equal(config.status, 200);
    assert.equal(start.status, 200);
    assert.equal(start.body.state.running, true);
    assert.equal(start.body.state.runtime.pid > 0, true);
    assert.match(start.body.state.runtime.command, /node|node\.exe/i);
    assert.equal(stop.status, 200);
    assert.equal(stop.body.state.running, false);
  } finally {
    await apiServer.stop();
    await releaseServer.stop();
    resetLifecycleState();
    await rm(root, { recursive: true, force: true });
  }
});

test("start prefers an installed artifact command over a checked-in fixture command", async () => {
  resetLifecycleState();
  const { root, servicesRoot } = await makeTempServicesRoot();
  const assetName = "downloaded-service.zip";
  const releaseServer = await startFakeGitHubReleaseServer(assetName, createZipWithObservableRuntimeScript());
  await writeManifest(servicesRoot, "downloaded-service", {
    ...createReleaseBackedManifest(releaseServer, assetName, "Service should run from the installed artifact."),
    executable: process.execPath,
    args: ["./runtime/local-fixture-should-not-run.mjs"],
  });
  const apiServer = await startApiServer({ port: 0, servicesRoot });

  try {
    const install = await postJson(`${apiServer.url}/api/services/downloaded-service/install`, { confirm: true });
    const config = await postJson(`${apiServer.url}/api/services/downloaded-service/config`, { confirm: true });
    const start = await postJson(`${apiServer.url}/api/services/downloaded-service/start`, { confirm: true });
    const extractedPath = install.body.state.installArtifacts.artifact.extractedPath;
    const cwdProofPath = path.join(servicesRoot, "downloaded-service", "artifact-cwd.txt");
    const cwdProof = await waitFor(() => readFile(cwdProofPath, "utf8"));
    const stop = await postJson(`${apiServer.url}/api/services/downloaded-service/stop`, { confirm: true });

    assert.equal(config.status, 200);
    assert.equal(start.status, 200);
    assert.equal(start.body.state.running, true);
    assert.equal(path.resolve(cwdProof), path.resolve(servicesRoot, "downloaded-service"));
    assert.equal(start.body.state.runtime.command.includes(path.join(extractedPath, "runtime", "downloaded-service.mjs")), true);
    assert.match(start.body.state.runtime.command, /downloaded-service\.mjs/);
    assert.doesNotMatch(start.body.state.runtime.command, /local-fixture-should-not-run/);
    assert.equal(stop.status, 200);
  } finally {
    await apiServer.stop();
    await releaseServer.stop();
    resetLifecycleState();
    await rm(root, { recursive: true, force: true });
  }
});

test("install reuses a preloaded archive without downloading it again", async () => {
  resetLifecycleState();
  const { root, servicesRoot } = await makeTempServicesRoot();
  const assetName = "downloaded-service.zip";
  const releaseServer = await startFakeGitHubReleaseServer(assetName, createZipWithRuntimeScript());
  const serviceRoot = await writeManifest(
    servicesRoot,
    "downloaded-service",
    createReleaseBackedManifest(releaseServer, assetName, "Service installed from a preloaded archive without redownloading it."),
  );
  const preloadedArchiveDir = path.join(serviceRoot, ".state", "artifacts", "2026.4.23-fixture");
  await mkdir(preloadedArchiveDir, { recursive: true });
  await writeFile(path.join(preloadedArchiveDir, assetName), createZipWithRuntimeScript());
  const apiServer = await startApiServer({ port: 0, servicesRoot });

  try {
    const install = await postJson(`${apiServer.url}/api/services/downloaded-service/install`, { confirm: true });
    const stored = await readStoredState(serviceRoot);

    assert.equal(install.status, 200);
    assert.equal(stored.install?.artifact?.archivePath?.endsWith(assetName), true);
    assert.equal(releaseServer.getRequestCount(), 0);
  } finally {
    await apiServer.stop();
    await releaseServer.stop();
    resetLifecycleState();
    await rm(root, { recursive: true, force: true });
  }
});

test("install fails clearly when release metadata does not contain the requested artifact", async () => {
  resetLifecycleState();
  const { root, servicesRoot } = await makeTempServicesRoot();
  const assetName = "downloaded-service.zip";
  const releaseServer = await startFakeGitHubReleaseServer(assetName, createZipWithRuntimeScript(), {
    releaseAssetName: "other-service.zip",
  });
  const serviceRoot = await writeManifest(servicesRoot, "downloaded-service", createReleaseBackedManifest(releaseServer, assetName));
  const apiServer = await startApiServer({ port: 0, servicesRoot });

  try {
    const install = await postJson(`${apiServer.url}/api/services/downloaded-service/install`, { confirm: true });
    const stored = await readStoredState(serviceRoot);

    assert.equal(install.status, 500);
    assert.equal(install.body.error, "internal_error");
    assert.match(install.body.message, /did not contain asset "downloaded-service\.zip"/);
    assert.equal(stored.install, null);
  } finally {
    await apiServer.stop();
    await releaseServer.stop();
    resetLifecycleState();
    await rm(root, { recursive: true, force: true });
  }
});

test("install refuses a host the manifest publishes no artifact for with a typed 409, not an internal error", async () => {
  resetLifecycleState();
  const { root, servicesRoot } = await makeTempServicesRoot();
  const assetName = "downloaded-service.zip";
  const releaseServer = await startFakeGitHubReleaseServer(assetName, createZipWithRuntimeScript());
  const manifest = createReleaseBackedManifest(releaseServer, assetName);
  const foreign = process.platform === "win32" ? "linux" : "win32";
  manifest.artifact.platforms = { [foreign]: manifest.artifact.platforms.default };
  const serviceRoot = await writeManifest(servicesRoot, "downloaded-service", manifest);
  const apiServer = await startApiServer({ port: 0, servicesRoot });

  try {
    const install = await postJson(`${apiServer.url}/api/services/downloaded-service/install`, { confirm: true });
    const stored = await readStoredState(serviceRoot);

    assert.equal(install.status, 409);
    assert.equal(install.body.error, "artifact_platform_unsupported");
    assert.match(install.body.message, new RegExp(`"${process.platform}-${process.arch}" is not configured`));
    assert.equal(stored.install, null);
    assert.equal(releaseServer.getRequestCount(), 0);
  } finally {
    await apiServer.stop();
    await releaseServer.stop();
    resetLifecycleState();
    await rm(root, { recursive: true, force: true });
  }
});

test("install classifies GitHub release metadata rate limiting without exposing upstream response details", async () => {
  resetLifecycleState();
  const { root, servicesRoot } = await makeTempServicesRoot();
  const assetName = "downloaded-service.zip";
  const releaseServer = await startFakeGitHubReleaseServer(assetName, createZipWithRuntimeScript(), {
    releaseStatus: 403,
    releaseHeaders: { "x-ratelimit-remaining": "0" },
  });
  const serviceRoot = await writeManifest(servicesRoot, "downloaded-service", createReleaseBackedManifest(releaseServer, assetName));
  const apiServer = await startApiServer({ port: 0, servicesRoot });

  try {
    const install = await postJson(`${apiServer.url}/api/services/downloaded-service/install`, { confirm: true });
    const stored = await readStoredState(serviceRoot);

    assert.equal(install.status, 503);
    assert.equal(install.body.error, "github_release_metadata_rate_limited");
    assert.match(install.body.message, /temporarily rate limited/i);
    assert.doesNotMatch(JSON.stringify(install.body), /release metadata unavailable/);
    assert.equal(stored.install, null);
  } finally {
    await apiServer.stop();
    await releaseServer.stop();
    resetLifecycleState();
    await rm(root, { recursive: true, force: true });
  }
});

test("install fails clearly when the resolved artifact download URL is bad", async () => {
  resetLifecycleState();
  const { root, servicesRoot } = await makeTempServicesRoot();
  const assetName = "downloaded-service.zip";
  const releaseServer = await startFakeGitHubReleaseServer(assetName, createZipWithRuntimeScript(), {
    downloadStatus: 404,
  });
  const serviceRoot = await writeManifest(servicesRoot, "downloaded-service", createReleaseBackedManifest(releaseServer, assetName));
  const apiServer = await startApiServer({ port: 0, servicesRoot });

  try {
    const install = await postJson(`${apiServer.url}/api/services/downloaded-service/install`, { confirm: true });
    const stored = await readStoredState(serviceRoot);

    assert.equal(install.status, 500);
    assert.equal(install.body.error, "internal_error");
    assert.match(install.body.message, /Failed to download service artifact/);
    assert.match(install.body.message, /404/);
    assert.equal(stored.install, null);
    assert.equal(releaseServer.getRequestCount(), 1);
  } finally {
    await apiServer.stop();
    await releaseServer.stop();
    resetLifecycleState();
    await rm(root, { recursive: true, force: true });
  }
});

test("install retries a transient release-asset failure before checksum-bound extraction", async () => {
  resetLifecycleState();
  const { root, servicesRoot } = await makeTempServicesRoot();
  const assetName = "downloaded-service.zip";
  const archiveBytes = createZipWithRuntimeScript();
  const releaseServer = await startFakeGitHubReleaseServer(assetName, archiveBytes, {
    downloadStatuses: [504, 200],
  });
  const manifest = createReleaseBackedManifest(releaseServer, assetName);
  manifest.artifact.platforms.default.checksum = {
    algorithm: "sha256",
    value: sha256(archiveBytes),
  };
  const serviceRoot = await writeManifest(servicesRoot, "downloaded-service", manifest);
  const apiServer = await startApiServer({ port: 0, servicesRoot });

  try {
    const install = await postJson(`${apiServer.url}/api/services/downloaded-service/install`, { confirm: true });
    const stored = await readStoredState(serviceRoot);

    assert.equal(install.status, 200);
    assert.equal(releaseServer.getRequestCount(), 2);
    assert.equal(stored.install?.artifact?.checksum?.actual, sha256(archiveBytes));
  } finally {
    await apiServer.stop();
    await releaseServer.stop();
    resetLifecycleState();
    await rm(root, { recursive: true, force: true });
  }
});

test("install exhausts the bounded retry budget for a transient release-asset failure", async () => {
  resetLifecycleState();
  const { root, servicesRoot } = await makeTempServicesRoot();
  const assetName = "downloaded-service.zip";
  const releaseServer = await startFakeGitHubReleaseServer(assetName, createZipWithRuntimeScript(), {
    downloadStatus: 504,
  });
  const serviceRoot = await writeManifest(servicesRoot, "downloaded-service", createReleaseBackedManifest(releaseServer, assetName));
  const apiServer = await startApiServer({ port: 0, servicesRoot });

  try {
    const install = await postJson(`${apiServer.url}/api/services/downloaded-service/install`, { confirm: true });

    assert.equal(install.status, 500);
    assert.match(install.body.message, /504/);
    assert.equal(releaseServer.getRequestCount(), 3);
  } finally {
    await apiServer.stop();
    await releaseServer.stop();
    resetLifecycleState();
    await rm(root, { recursive: true, force: true });
  }
});
