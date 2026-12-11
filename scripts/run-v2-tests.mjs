import { spawn } from "node:child_process";
import { lstat, mkdir, mkdtemp, readdir, realpath } from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

export const v2TestFiles = Object.freeze([
  "tests/operator-v2-contract.test.js",
  "tests/operator-v2-routes.test.js",
  "tests/operator-v2-projections.test.js",
  "tests/operator-v2-permission-availability.test.js",
  "tests/operator-v2-fleet.test.js",
  "tests/operator-v2-fleet-runtime-actions.test.js",
  "tests/operator-v2-terminal.test.js",
  "tests/operator-v2-terminal-routes.test.js",
  "tests/operator-v2-admin-projections.test.js",
  "tests/operator-v2-admin-routes.test.js",
  "tests/operator-v2-forms.test.js",
  "tests/operator-v2-config-history.test.js",
  "tests/operator-v2-mutations.test.js",
  "tests/operator-v2-queue-plan.test.js",
  "tests/operator-v2-removal-routes.test.js",
  "tests/operator-v2-removal.test.js",
  "tests/operator-v2-instances.test.js",
  "tests/operator-v2-instances-routes.test.js",
  "tests/operator-v2-secrets-broker.test.js",
  "tests/operator-v2-secrets-broker-routes.test.js",
  "tests/operator-v2-catalog.test.js",
  "tests/operator-v2-catalog-routes.test.js",
  "tests/operator-v2-register.test.js",
  "tests/operator-v2-register-routes.test.js",
  "tests/operator-v2-telemetry.test.js",
  "tests/operator-v2-telemetry-routes.test.js",
]);
const inputKeys = ["SERVICE_LASSO_WORKSPACE_ROOT", "SERVICE_LASSO_INSTANCE_REGISTRY_PATH", "SERVICE_LASSO_HOST_PORT_REGISTRY_PATH"];

// Resolve existing parents too, so a missing leaf beneath a redirected parent
// cannot alias the ordinary workspace or host registry files.
async function resolvedPath(value) {
  let current = path.resolve(value);
  const suffix = [];
  for (;;) {
    try { return path.join(await realpath(current), ...suffix.reverse()); }
    catch (error) {
      if (error.code !== "ENOENT") throw error;
      const parent = path.dirname(current);
      if (parent === current) throw error;
      suffix.push(path.basename(current));
      current = parent;
    }
  }
}
const pathKey = value => process.platform === "win32" ? value.toLowerCase() : value;

export async function v2TestInputs(environment = process.env, cwd = process.cwd()) {
  const supplied = inputKeys.filter(key => environment[key] !== undefined);
  if (supplied.length !== 0 && supplied.length !== inputKeys.length) {
    throw new Error("Provide workspace, instance registry and host port registry together.");
  }
  let ownedRoot = null;
  let inputs;
  if (supplied.length) {
    for (const key of inputKeys) {
      const value = environment[key];
      if (!value || value.includes("\0") || !path.isAbsolute(value)) throw new Error("Isolated test inputs must be non-empty absolute paths.");
    }
    inputs = Object.fromEntries(inputKeys.map(key => [key, environment[key]]));
  } else {
    ownedRoot = await mkdtemp(path.join(os.tmpdir(), "service-lasso-v2-test-state-"));
    inputs = {
      SERVICE_LASSO_WORKSPACE_ROOT: path.join(ownedRoot, "workspace"),
      SERVICE_LASSO_INSTANCE_REGISTRY_PATH: path.join(ownedRoot, "instances.json"),
      SERVICE_LASSO_HOST_PORT_REGISTRY_PATH: path.join(ownedRoot, "endpoint-allocations.json"),
    };
  }
  const actual = await Promise.all(inputKeys.map(key => resolvedPath(inputs[key]).then(pathKey)));
  if (new Set(actual).size !== inputKeys.length) throw new Error("Isolated test inputs must resolve to distinct paths.");
  const defaults = await Promise.all([
    path.resolve(cwd, "workspace"),
    path.join(os.homedir(), ".service-lasso", "instances.json"),
    path.join(os.homedir(), ".service-lasso", "endpoint-allocations.json"),
  ].map(value => resolvedPath(value).then(pathKey)));
  if (actual.some(value => defaults.includes(value))) throw new Error("V2 test state must be isolated from normal runtime defaults.");
  if (supplied.length) {
    const entries = await Promise.all(inputKeys.map(async key => {
      try { return await lstat(inputs[key]); }
      catch (error) { if (error.code === "ENOENT") return null; throw error; }
    }));
    if (entries[1] || entries[2] || entries[0] && (!entries[0].isDirectory() || (await readdir(inputs.SERVICE_LASSO_WORKSPACE_ROOT)).length !== 0)) {
      throw new Error("Provide fresh isolated test paths; existing workspace data and registry files are preserved.");
    }
  }
  await mkdir(inputs.SERVICE_LASSO_WORKSPACE_ROOT, { recursive: true });
  await mkdir(path.dirname(inputs.SERVICE_LASSO_INSTANCE_REGISTRY_PATH), { recursive: true });
  await mkdir(path.dirname(inputs.SERVICE_LASSO_HOST_PORT_REGISTRY_PATH), { recursive: true });
  return { inputs, ownedRoot };
}

export function v2TestArguments(extra = []) {
  const coverage = "--experimental-test-coverage";
  return [
    ...(extra.includes(coverage) ? [coverage] : []),
    "--test", "--test-concurrency=1", ...v2TestFiles,
    ...extra.filter(value => value !== coverage),
  ];
}

export function runV2Node(args, environment) {
  const child = spawn(process.execPath, args, { env: environment, stdio: "inherit", windowsHide: true });
  const interrupt = () => child.kill("SIGINT");
  const terminate = () => child.kill("SIGTERM");
  process.on("SIGINT", interrupt);
  process.on("SIGTERM", terminate);
  let spawnError;
  child.once("error", error => { spawnError = error; });
  return new Promise(resolve => {
    child.once("close", (code, signal) => {
      process.removeListener("SIGINT", interrupt);
      process.removeListener("SIGTERM", terminate);
      resolve({ code, signal, spawnError });
    });
  });
}

export function reflectV2NodeClose(result) {
  if (result.spawnError) throw result.spawnError;
  if (result.signal) process.kill(process.pid, result.signal);
  else process.exitCode = result.code ?? 1;
}

if (process.argv[1] && pathKey(await realpath(process.argv[1])) === pathKey(fileURLToPath(import.meta.url))) {
  try {
    const { inputs, ownedRoot } = await v2TestInputs();
    if (ownedRoot) console.log(`# V2 isolated test state retained at ${ownedRoot}`);
    const result = await runV2Node(v2TestArguments(process.argv.slice(2)), { ...process.env, ...inputs });
    reflectV2NodeClose(result);
  } catch (error) {
    console.error(error.message);
    process.exitCode = 1;
  }
}
