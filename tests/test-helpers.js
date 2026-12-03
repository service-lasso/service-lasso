import os from "node:os";
import path from "node:path";
import { mkdtemp, mkdir, readdir, rm, writeFile, realpath } from "node:fs/promises";
import { bootstrapSecretsBrokerVault } from "../dist/runtime/broker/runtime.js";

async function removeDirectoryWithRetry(targetPath, attempts = 5) {
  for (let index = 0; index < attempts; index += 1) {
    try {
      await rm(targetPath, { recursive: true, force: true });
      return;
    } catch (error) {
      if (!error || typeof error !== "object" || !("code" in error)) {
        throw error;
      }

      if ((error.code !== "EPERM" && error.code !== "EBUSY") || index === attempts - 1) {
        throw error;
      }

      await new Promise((resolve) => setTimeout(resolve, 50 * (index + 1)));
    }
  }
}

export async function clearPersistedFixtureState(servicesRoot) {
  const entries = await readdir(servicesRoot, { withFileTypes: true });

  await Promise.all(
    entries
      .filter((entry) => entry.isDirectory())
      .flatMap((entry) => [
        removeDirectoryWithRetry(path.join(servicesRoot, entry.name, ".state")),
        removeDirectoryWithRetry(path.join(servicesRoot, entry.name, "logs")),
      ]),
  );
}

// macOS os.tmpdir() lives under /var, a symlink to /private/var. Child processes report their
// physical cwd, so fixtures on darwin use the canonical path to compare like with like.
export async function makeCanonicalTempDir(prefix) {
  const created = await mkdtemp(path.join(os.tmpdir(), prefix));
  return process.platform === "darwin" ? await realpath(created) : created;
}

export async function makeTempServicesRoot(prefix = "service-lasso-fixture-") {
  const tempRoot = await makeCanonicalTempDir(prefix);
  const servicesRoot = path.join(tempRoot, "services");
  const workspaceRoot = path.join(tempRoot, "workspace");
  await mkdir(servicesRoot, { recursive: true });
  await mkdir(workspaceRoot, { recursive: true });
  return { tempRoot, servicesRoot, workspaceRoot };
}

export async function ensureTestSecretsBrokerReady(workspaceRoot) {
  const command = path.join(workspaceRoot, ".test-fixtures", "secretsbroker");
  await mkdir(path.dirname(command), { recursive: true });
  await writeFile(command, "test-only broker command placeholder\n", "utf8");
  return await bootstrapSecretsBrokerVault(
    workspaceRoot,
    { getById: () => ({ manifest: { id: "@secretsbroker" } }) },
    {
      brokerCommand: { command, cwd: workspaceRoot },
      runCommand: async (_command, _cwd, args, environment) => {
        if (args[0] === "key" && args[1] === "initialize") {
          await writeFile(environment.SECRETSBROKER_STORE_PATH, "encrypted-test-store\n", "utf8");
          return JSON.stringify({ available: true, outcome: "ready", state: "ready", keyId: "key_test", keyVersion: "v1" });
        }
        if (args[0] === "key" && args[1] === "import") {
          await writeFile(environment.SECRETSBROKER_WRAPPER_PATH, "protected-test-wrapper\n", "utf8");
          return JSON.stringify({ available: true, outcome: "ready", state: "ready", keyId: "key_test", keyVersion: "v1" });
        }
        if (args[0] === "key" && (args[1] === "status" || args[1] === "wrapper-status")) {
          return JSON.stringify({
            available: true,
            outcome: "ready",
            state: "ready",
            keyId: "key_test",
            keyVersion: "v1",
            wrapper: { keyId: "key_test", keyVersion: "v1" },
          });
        }
        throw new Error("Unexpected test Broker bootstrap command.");
      },
    },
  );
}

export async function writeManifest(servicesRoot, serviceId, body) {
  const serviceRoot = path.join(servicesRoot, serviceId);
  await mkdir(serviceRoot, { recursive: true });
  await writeFile(path.join(serviceRoot, "service.json"), JSON.stringify(body, null, 2));
  return serviceRoot;
}

/**
 * Seed the durable, non-secret Broker state for fixtures that deliberately run
 * a generic mock daemon instead of a released Broker artifact. Production
 * bootstrap still requires installed artifacts when it must initialize this
 * state itself.
 */
export async function seedInitializedSecretsBrokerFixture(serviceRoot) {
  const paths = resolveSecretsBrokerDataPaths(serviceRoot);
  await mkdir(paths.brokerStateDir, { recursive: true });
  await mkdir(path.dirname(paths.storePath), { recursive: true });
  await writeFile(paths.storePath, JSON.stringify({ version: 1, fixture: true }), { mode: 0o600 });
  await writeFile(paths.masterKeyFile, "fixture-master-key\n", { mode: 0o600 });
  await writeSecretsBrokerOperatorConfig(serviceRoot, {
    version: 1,
    storePath: paths.storePath,
    auditPath: paths.auditPath,
    masterKeyFile: paths.masterKeyFile,
    apiToken: "fixture-operator-token",
    initializedAt: new Date(0).toISOString(),
  });
}

export async function writeExecutableFixtureService(
  servicesRoot,
  serviceId,
  options = {},
) {
  const {
    autoExitMs = null,
    exitCode = 0,
    healthcheck = { type: "process" },
    healthchecks = undefined,
    readyFileAfterMs = null,
    readyFileRelativePath = "./runtime/ready.txt",
    captureEnvKeys = [],
    captureEnvFileRelativePath = "./runtime/env.json",
    stdoutLines = [],
    stderrLines = [],
    env = {},
    globalenv = {},
    autostart = undefined,
    monitoring = undefined,
    restartPolicy = undefined,
    doctor = undefined,
    endpoints = undefined,
    ports = undefined,
    serviceorder = undefined,
    execconfig = undefined,
    depend_on = undefined,
    requires = undefined,
    provides = undefined,
    execservice = undefined,
    urls = undefined,
    install = undefined,
    config = undefined,
    setup = undefined,
    actions = undefined,
    role = undefined,
    enabled = undefined,
    broker = undefined,
    outputvarregex = undefined,
    exitFileRelativePath = null,
    ignoreSignals = false,
  } = options;

  const serviceRoot = path.join(servicesRoot, serviceId);
  const runtimeRoot = path.join(serviceRoot, "runtime");
  await mkdir(runtimeRoot, { recursive: true });

  const scriptPath = path.join(runtimeRoot, "fixture-service.mjs");
  const scriptSource = `
import path from "node:path";
import { access, mkdir, unlink, writeFile } from "node:fs/promises";

const heartbeat = setInterval(() => {}, 1000);
const exitCode = Number(process.env.FIXTURE_EXIT_CODE ?? "${exitCode}");
const autoExitMs = Number(process.env.FIXTURE_AUTO_EXIT_MS ?? "${autoExitMs ?? ""}");
const readyFileRelativePath = process.env.FIXTURE_READY_FILE ?? "";
const readyFileDelayMs = Number(process.env.FIXTURE_READY_FILE_DELAY_MS ?? "");
const captureEnvPath = process.env.FIXTURE_CAPTURE_ENV_FILE ?? "";
const exitFileRelativePath = process.env.FIXTURE_EXIT_FILE ?? "";
const captureEnvKeys = process.env.FIXTURE_CAPTURE_ENV_KEYS
  ? JSON.parse(process.env.FIXTURE_CAPTURE_ENV_KEYS)
  : [];
const stdoutLines = process.env.FIXTURE_STDOUT_LINES
  ? JSON.parse(process.env.FIXTURE_STDOUT_LINES)
  : [];
const stderrLines = process.env.FIXTURE_STDERR_LINES
  ? JSON.parse(process.env.FIXTURE_STDERR_LINES)
  : [];

function shutdown() {
  clearInterval(heartbeat);
  if (exitWatcher) clearInterval(exitWatcher);
  process.exit(0);
}

let exitingFromFile = false;
const exitWatcher = exitFileRelativePath
  ? setInterval(async () => {
      if (exitingFromFile) return;
      try {
        await access(path.resolve(process.cwd(), exitFileRelativePath));
      } catch {
        return;
      }
      exitingFromFile = true;
      await unlink(path.resolve(process.cwd(), exitFileRelativePath)).catch(() => {});
      clearInterval(heartbeat);
      clearInterval(exitWatcher);
      process.exit(exitCode);
    }, 50)
  : null;

async function writeReadyFile() {
  const targetPath = path.resolve(process.cwd(), readyFileRelativePath);
  await mkdir(path.dirname(targetPath), { recursive: true });
  await writeFile(targetPath, "ready");
}

async function writeEnvSnapshot() {
  const targetPath = path.resolve(process.cwd(), captureEnvPath);
  await mkdir(path.dirname(targetPath), { recursive: true });
  const payload = Object.fromEntries(captureEnvKeys.map((key) => [key, process.env[key] ?? null]));
  await writeFile(targetPath, JSON.stringify(payload, null, 2));
}

process.on("SIGTERM", ${ignoreSignals ? "() => {}" : "shutdown"});
process.on("SIGINT", ${ignoreSignals ? "() => {}" : "shutdown"});

if (captureEnvPath && Array.isArray(captureEnvKeys) && captureEnvKeys.length > 0) {
  void writeEnvSnapshot();
}

for (const line of stdoutLines) {
  console.log(String(line));
}

for (const line of stderrLines) {
  console.error(String(line));
}

if (readyFileRelativePath && Number.isFinite(readyFileDelayMs) && readyFileDelayMs >= 0) {
  setTimeout(() => {
    void writeReadyFile();
  }, readyFileDelayMs);
}

if (Number.isFinite(autoExitMs) && autoExitMs > 0) {
  setTimeout(() => {
    clearInterval(heartbeat);
    process.exit(exitCode);
  }, autoExitMs);
}
`.trim();

  await writeFile(scriptPath, scriptSource);
  await writeManifest(servicesRoot, serviceId, {
    id: serviceId,
    name: serviceId,
    description: `Executable fixture for ${serviceId}.`,
    role,
    enabled,
    executable: process.execPath,
    args: [path.relative(serviceRoot, scriptPath)],
    env: {
      FIXTURE_EXIT_CODE: String(exitCode),
      ...env,
      ...(autoExitMs !== null ? { FIXTURE_AUTO_EXIT_MS: String(autoExitMs) } : {}),
      ...(readyFileAfterMs !== null
        ? {
            FIXTURE_READY_FILE: readyFileRelativePath,
            FIXTURE_READY_FILE_DELAY_MS: String(readyFileAfterMs),
          }
        : {}),
      ...(captureEnvKeys.length > 0
        ? {
            FIXTURE_CAPTURE_ENV_FILE: captureEnvFileRelativePath,
            FIXTURE_CAPTURE_ENV_KEYS: JSON.stringify(captureEnvKeys),
          }
        : {}),
      ...(exitFileRelativePath !== null ? { FIXTURE_EXIT_FILE: exitFileRelativePath } : {}),
      ...(stdoutLines.length > 0
        ? {
            FIXTURE_STDOUT_LINES: JSON.stringify(stdoutLines),
          }
        : {}),
      ...(stderrLines.length > 0
        ? {
            FIXTURE_STDERR_LINES: JSON.stringify(stderrLines),
          }
        : {}),
    },
    globalenv,
    outputvarregex,
    broker,
    outputvarregex,
    autostart,
    monitoring,
    restartPolicy,
    doctor,
    endpoints,
    ports,
    endpoints,
    serviceorder,
    execconfig,
    depend_on,
    requires,
    provides,
    execservice,
    urls,
    install,
    config,
    setup,
    actions,
    ...(healthchecks === undefined
      ? { healthcheck: healthcheck === null ? undefined : healthcheck }
      : { healthchecks }),
  });

  return { serviceRoot, scriptPath };
}
