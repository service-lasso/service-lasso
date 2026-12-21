import { randomBytes } from "node:crypto";
import { mkdtemp, rm } from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { extractPlatformReleaseArchive, installCatalogOperator, stageReleaseArtifact } from "./release-artifact-lib.mjs";
import { runConptyHelper } from "./operator-tui-conpty-runner.mjs";
import { createOwnedUnavailableEndpoint } from "./operator-tui-conpty-endpoint.mjs";

import { createGaProbeCatalog, verifyGaProbeCatalog, isolateGaProbeRegistries } from "./operator-tool-ga-probe.mjs";

const repoRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
if (process.platform !== "win32") {
  console.log(JSON.stringify({ ok: true, classification: "not_applicable" }));
  process.exit(0);
}
if (process.arch !== "x64") throw new Error("Windows ConPTY qualification supports only win32-amd64.");

const tempRoot = await mkdtemp(path.join(os.tmpdir(), "service-lasso-tui-conpty-"));
const outputRoot = path.join(tempRoot, "artifacts");
const helperPath = path.join(repoRoot, "scripts", "verify-operator-tui-conpty.py");
let extractedCoreArchive;
let apiServer;
let restoreRegistries;
let catalogProof;
let unavailableEndpoint;
const previousLocalAdminToken = process.env.SERVICE_LASSO_LOCAL_ADMIN_TOKEN;

function ownedLoopbackUnavailableEndpoint() {
  return createOwnedUnavailableEndpoint().then((endpoint) => {
    unavailableEndpoint = endpoint;
    return endpoint.url;
  });
}

async function closeUnavailableEndpoint() {
  const endpoint = unavailableEndpoint;
  unavailableEndpoint = undefined;
  await endpoint?.close();
}

let primaryFailure;
try {
  const staged = await stageReleaseArtifact({ repoRoot, outputRoot });
  const coreArchive = staged.platformArchives.find((archive) => archive.platform === "win32");
  if (!coreArchive) throw new Error("missing Windows Core release archive");
  extractedCoreArchive = await extractPlatformReleaseArchive({ archivePath: coreArchive.archivePath, artifactName: staged.artifactName, platform: "win32" });
  const coreRoot = extractedCoreArchive.extractedRoot;
  const installedTui = await installCatalogOperator({ artifactRoot: coreRoot, id: "@tui" });
  const tuiExecutable = installedTui.executable;
  const stableGa = true;
  const unavailableUrl = await ownedLoopbackUnavailableEndpoint();
  const unavailableToken = randomBytes(32).toString("base64url");
  const safeProbe = await runConptyHelper({ helperPath, executable: tuiExecutable, mode: "unavailable", stableGa, apiUrl: unavailableUrl, apiToken: unavailableToken });
  await closeUnavailableEndpoint();
  const connectedToken = randomBytes(32).toString("base64url");
  process.env.SERVICE_LASSO_LOCAL_ADMIN_TOKEN = connectedToken;
  restoreRegistries = isolateGaProbeRegistries(tempRoot);
  const probeServicesRoot = stableGa ? await createGaProbeCatalog(tempRoot) : path.join(repoRoot, "services");
  const core = await import(pathToFileURL(path.join(coreRoot, "packages", "core", "index.js")).href);
  apiServer = await core.startApiServer({ port: 0, servicesRoot: probeServicesRoot, workspaceRoot: path.join(tempRoot, "workspace"), autostart: false, monitor: false, updateScheduler: false });
  if (stableGa) catalogProof = await verifyGaProbeCatalog(apiServer.url, connectedToken);
  const connectedProbe = await runConptyHelper({ helperPath, executable: tuiExecutable, mode: "connected", stableGa, apiUrl: apiServer.url, apiToken: connectedToken });
  console.log(JSON.stringify({ ok: true, evidence: "direct-conpty", platform: "win32-amd64", safeStartup: safeProbe.startup, connectedDashboard: connectedProbe.startup, navigation: connectedProbe.navigation, exit: connectedProbe.exit, artifact: staged.artifactName, ...(catalogProof ? { catalogProof } : {}) }));
} catch (error) {
  primaryFailure = error;
  if (error?.conptyStage) console.error(`Windows ConPTY failure stage: ${error.conptyStage}`);
  throw error;
} finally {
  const cleanupFailures = [];
  for (const cleanup of [
    () => apiServer?.stop(),
    () => restoreRegistries?.(),
    () => closeUnavailableEndpoint(),
    () => extractedCoreArchive?.cleanup(),
    () => rm(tempRoot, { recursive: true, force: true }),
    () => {
      if (previousLocalAdminToken === undefined) delete process.env.SERVICE_LASSO_LOCAL_ADMIN_TOKEN;
      else process.env.SERVICE_LASSO_LOCAL_ADMIN_TOKEN = previousLocalAdminToken;
    },
  ]) {
    try {
      await cleanup();
    } catch (error) {
      cleanupFailures.push(error);
    }
  }
  if (cleanupFailures.length && !primaryFailure) throw new AggregateError(cleanupFailures, "Windows ConPTY qualification cleanup failed.");
}
