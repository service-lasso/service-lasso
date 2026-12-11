import test from "node:test";
import assert from "node:assert/strict";
import { mkdir, mkdtemp, readFile, rm, symlink, writeFile } from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { spawn } from "node:child_process";
import { fileURLToPath, pathToFileURL } from "node:url";
import { v2TestArguments, v2TestFiles, v2TestInputs } from "../scripts/run-v2-tests.mjs";

const repoRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const keys = ["SERVICE_LASSO_WORKSPACE_ROOT", "SERVICE_LASSO_INSTANCE_REGISTRY_PATH", "SERVICE_LASSO_HOST_PORT_REGISTRY_PATH"];
const inputs = root => ({
  SERVICE_LASSO_WORKSPACE_ROOT: path.join(root, "workspace"),
  SERVICE_LASSO_INSTANCE_REGISTRY_PATH: path.join(root, "instances.json"),
  SERVICE_LASSO_HOST_PORT_REGISTRY_PATH: path.join(root, "ports.json"),
});

test("AP-8 default v2 state uses an owned directory and explicit paths stay isolated", async () => {
  const generated = await v2TestInputs({});
  const root = await mkdtemp(path.join(os.tmpdir(), "v2-state-inputs-"));
  try {
    assert.ok(generated.ownedRoot);
    assert.equal(new Set(Object.values(generated.inputs)).size, 3);
    for (const value of Object.values(generated.inputs)) assert.ok(value.startsWith(generated.ownedRoot + path.sep));
    assert.notEqual(generated.inputs.SERVICE_LASSO_INSTANCE_REGISTRY_PATH, path.join(os.homedir(), ".service-lasso", "instances.json"));
    assert.notEqual(generated.inputs.SERVICE_LASSO_HOST_PORT_REGISTRY_PATH, path.join(os.homedir(), ".service-lasso", "endpoint-allocations.json"));
    assert.notEqual(generated.inputs.SERVICE_LASSO_WORKSPACE_ROOT, path.join(repoRoot, "workspace"));
    const explicit = inputs(root);
    assert.deepEqual((await v2TestInputs(explicit)).inputs, explicit);
    await assert.rejects(v2TestInputs({ [keys[0]]: explicit[keys[0]] }), /together/);
    await assert.rejects(v2TestInputs({ ...explicit, [keys[1]]: "relative.json" }), /absolute/);
    await assert.rejects(v2TestInputs({ ...explicit, [keys[1]]: explicit[keys[0]] }), /distinct/);
    await assert.rejects(v2TestInputs({ ...explicit, [keys[1]]: path.join(os.homedir(), ".service-lasso", "instances.json") }), /normal runtime defaults/);
    await assert.rejects(v2TestInputs({ ...explicit, [keys[0]]: path.join(repoRoot, "workspace") }), /normal runtime defaults/);
  } finally {
    await rm(generated.ownedRoot, { recursive: true, force: true });
    await rm(root, { recursive: true, force: true });
  }
});

test("AP-8 redirected parents cannot alias normal runtime defaults", async () => {
  const root = await mkdtemp(path.join(os.tmpdir(), "v2-state-alias-"));
  try {
    const link = path.join(root, "home-alias");
    await symlink(os.homedir(), link, process.platform === "win32" ? "junction" : "dir");
    await assert.rejects(v2TestInputs({ ...inputs(root), SERVICE_LASSO_INSTANCE_REGISTRY_PATH: path.join(link, ".service-lasso", "instances.json") }), /normal runtime defaults/);
  } finally { await rm(root, { recursive: true, force: true }); }
});

test("AP-8 explicit existing workspace or registry data remains untouched", async () => {
  const root = await mkdtemp(path.join(os.tmpdir(), "v2-state-preserved-"));
  const supplied = inputs(root);
  const sentinel = "owned foreign-state sentinel";
  try {
    await mkdir(supplied.SERVICE_LASSO_WORKSPACE_ROOT);
    const source = path.join(supplied.SERVICE_LASSO_WORKSPACE_ROOT, "existing-state.json");
    await writeFile(source, sentinel);
    await assert.rejects(v2TestInputs(supplied), /fresh isolated/);
    assert.equal(await readFile(source, "utf8"), sentinel);
    await rm(source);
    for (const key of keys.slice(1)) {
      await writeFile(supplied[key], sentinel);
      await assert.rejects(v2TestInputs(supplied), /fresh isolated/);
      assert.equal(await readFile(supplied[key], "utf8"), sentinel);
      await rm(supplied[key]);
    }
    const target = path.join(root, "preserved-target");
    await mkdir(target);
    const targetFile = path.join(target, "state.json");
    await writeFile(targetFile, sentinel);
    for (const key of keys.slice(1)) {
      await symlink(target, supplied[key], process.platform === "win32" ? "junction" : "dir");
      await assert.rejects(v2TestInputs(supplied), /fresh isolated/);
      assert.equal(await readFile(targetFile, "utf8"), sentinel);
      await rm(supplied[key], { recursive: true, force: true });
    }
    assert.deepEqual((await v2TestInputs(supplied)).inputs, supplied);
  } finally { await rm(root, { recursive: true, force: true }); }
});

test("AP-8 the v2 roster, serial scheduling and coverage flag preserve their normal entrypoints", async () => {
  assert.deepEqual(v2TestFiles, [
    "tests/operator-v2-contract.test.js", "tests/operator-v2-routes.test.js", "tests/operator-v2-projections.test.js",
    "tests/operator-v2-permission-availability.test.js", "tests/operator-v2-fleet.test.js", "tests/operator-v2-fleet-runtime-actions.test.js", "tests/operator-v2-terminal.test.js",
    "tests/operator-v2-terminal-routes.test.js", "tests/operator-v2-admin-projections.test.js", "tests/operator-v2-admin-routes.test.js",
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
    "tests/operator-v2-telemetry.test.js", "tests/operator-v2-telemetry-routes.test.js",
  ]);
  assert.deepEqual(v2TestArguments(), ["--test", "--test-concurrency=1", ...v2TestFiles]);
  assert.deepEqual(v2TestArguments(["--experimental-test-coverage"]), ["--experimental-test-coverage", "--test", "--test-concurrency=1", ...v2TestFiles]);
  const packageJson = JSON.parse(await readFile(path.join(repoRoot, "package.json"), "utf8"));
  assert.equal(packageJson.scripts.test, "node scripts/run-tests-isolated.mjs");
  assert.match(packageJson.scripts["test:v2"], /npm run build && node scripts\/run-v2-tests\.mjs$/);
  assert.match(packageJson.scripts["test:v2:coverage"], /run-v2-tests\.mjs --experimental-test-coverage$/);
});

function runProbe(childCode) {
  const moduleUrl = pathToFileURL(path.join(repoRoot, "scripts/run-v2-tests.mjs")).href;
  const code = `import {runV2Node,reflectV2NodeClose} from ${JSON.stringify(moduleUrl)};
import {writeSync} from 'node:fs';
const result=await runV2Node(['-e',${JSON.stringify(childCode)}],process.env);
writeSync(1,'\\nCLOSE:'+JSON.stringify({code:result.code,signal:result.signal})+'\\n');
reflectV2NodeClose(result);`;
  return runProcess(["--input-type=module", "-e", code]);
}

function runProcess(args, environment = process.env) {
  const child = spawn(process.execPath, args, { env: environment, stdio: ["ignore", "pipe", "pipe"], windowsHide: true });
  let stdout = "";
  let stderr = "";
  child.stdout.on("data", chunk => { stdout += chunk; });
  child.stderr.on("data", chunk => { stderr += chunk; });
  return new Promise((resolve, reject) => {
    child.once("error", reject);
    child.once("close", (code, signal) => resolve({ code, signal, stdout, stderr }));
  });
}

test("AP-8 the actual entrypoint rejects partial inputs before spawning tests", async () => {
  const root = await mkdtemp(path.join(os.tmpdir(), "v2-entrypoint-partial-"));
  try {
    const environment = { ...process.env, SERVICE_LASSO_WORKSPACE_ROOT: path.join(root, "workspace") };
    delete environment.SERVICE_LASSO_INSTANCE_REGISTRY_PATH;
    delete environment.SERVICE_LASSO_HOST_PORT_REGISTRY_PATH;
    const result = await runProcess([path.join(repoRoot, "scripts/run-v2-tests.mjs")], environment);
    assert.equal(result.code, 1);
    assert.equal(result.signal, null);
    assert.match(result.stderr, /together/);
    assert.doesNotMatch(result.stdout, /TAP version/);
  } finally { await rm(root, { recursive: true, force: true }); }
});

test("AP-8 actual Node output and nonzero exit survive the wrapper", async () => {
  const result = await runProbe("process.stdout.write('visible TAP');process.stderr.write('visible stderr');process.exitCode=23");
  assert.equal(result.code, 23);
  assert.equal(result.signal, null);
  assert.match(result.stdout, /visible TAP/);
  assert.equal(result.stderr, "visible stderr");
});

test("AP-8 the wrapper reflects the actual Node close signal or platform exit", async () => {
  const result = await runProbe("process.kill(process.pid,'SIGTERM')");
  const original = JSON.parse(result.stdout.split("CLOSE:")[1].trim());
  assert.deepEqual({ code: result.code, signal: result.signal }, original);
});
