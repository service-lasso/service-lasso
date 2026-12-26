import {tmpdir} from "node:os";
// Generated roots only. Compare the actual Rust producer with the previous reader.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtemp, readFile, rm, stat } from "node:fs/promises";
import { brokerTrial } from "./broker-trial.mjs";
import { join, resolve } from "node:path";
import { readSecretsBrokerRuntimeCredentials } from "../../dist/runtime/broker/runtime.js";
import { readRuntimeSetupStatus } from "../../dist/runtime/setup/first-run.js";

assert.equal(process.platform, "linux");
assert.equal(process.arch, "x64");
const trial = await brokerTrial(process.argv.slice(3));
const bin = resolve(process.argv[2]);
const root = await mkdtemp(join(trial.parent, "lasso-bootstrap-"));
const workspaceRoot = join(root, "workspace");
const state = join(workspaceRoot, ".service-lasso");
const identity = join(state, "secretsbroker", "runtime-credentials.json");
let verified = false;
function run(command, args, expected) {
  const result = spawnSync(join(bin, command), args, {
    env: { PATH: "", TMPDIR: tmpdir() },
    timeout: 150000,
    maxBuffer: 16384,
  });
  assert.equal(result.status, 0, "native bootstrap step failed");
  assert.equal(result.stderr.length, 0, "unexpected diagnostics");
  assert.ok(result.stdout.length < 256, "unexpected response");
  assert.ok(
    JSON.stringify(JSON.parse(result.stdout)) === JSON.stringify(expected),
    "unexpected result",
  );
}
try {
  run("lasso-gateway", ["--prepare-broker-workspace", workspaceRoot], {
    prepared: true,
  });
  run("examples/broker-bootstrap", [root, ...trial.flags], {
    ok: true,
    enrolled: true,
    duplicateDenied: true,
    reopen: true,
    stopped: true,
    restarted: true,
  });
  const previous = await readSecretsBrokerRuntimeCredentials(workspaceRoot);
  await assert.rejects(stat(previous.transport.socketPath), { code: "ENOENT" });
  assert.equal(previous.version, 1);
  assert.equal(
    (await readRuntimeSetupStatus({ workspaceRoot })).state,
    "not_required",
  );
  assert.equal((await stat(identity)).mode & 0o777, 0o600);
  const materials = [
    previous.apiToken,
    previous.launchSigningKey,
    previous.masterKey,
  ];
  assert.equal(new Set(materials).size, 3);
  const native = await readFile(join(state, "native-state", "state.json"));
  for (const value of materials) {
    assert.ok(/^[a-zA-Z0-9_-]{43}$/.test(value));
    assert.ok(!native.includes(value), "private material in native journal");
  }
  verified = true;
} finally {
  if (verified) await rm(root, { recursive: true, force: true });
  else console.error("Preserved failed protected bootstrap rehearsal", root);
}
console.log(
  JSON.stringify({
    ok: true,
    generatedOnly: true,
    previousReader: true,
    qualified: false,
  }),
);
