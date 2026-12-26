// Reference verification only, with credentials produced in a disposable Rust trial.
import {inspectOperator} from "./offline-enrollment.mjs";
import {
  materialFromState,
  readFirstRunEnvelope,
  readLocalOperatorAuthState,
} from "../../dist/runtime/auth/local-auth-store.js";
import { spawnSync } from "node:child_process";
import { join, resolve } from "node:path";
import { mkdtemp, rm, stat, readFile } from "node:fs/promises";
import { brokerTrial } from "./broker-trial.mjs";
import assert from "node:assert/strict";
const trial = await brokerTrial(process.argv.slice(3));
const bin = resolve(process.argv[2]);
assert.equal(process.platform, "linux");
assert.equal(process.arch, "x64");
for (const pending of [true, false]) {
  const root = await mkdtemp(join(trial.parent, "lasso-bootstrap-"));
  const workspace = join(root, "workspace");
  let passed = false;
  try {
    function native(name, args, expected) {
      const result = spawnSync(join(bin, name), args, {
        env: { PATH: "" },
        timeout: 180000,
        maxBuffer: 4096,
      });
      assert.equal(result.status, 0, "native generated operator trial failed");
      assert.ok(!result.stderr.length && result.stdout.length < 256);
      assert.ok(
        JSON.stringify(JSON.parse(result.stdout)) === JSON.stringify(expected),
        "unexpected receipt",
      );
    }
    native("lasso-gateway", ["--prepare-broker-workspace", workspace], {
      prepared: true,
    });
    native(
      "examples/operator-profile",
      [root, ...(pending ? ["pending"] : []), ...trial.flags],
      {
        ok: true,
        enrolled: true,
        duplicateDenied: true,
        reopen: true,
        stopped: true,
        restarted: true,
        operator: true,
        acknowledged: !pending,
      },
    );
    await inspectOperator(bin,workspace,pending);
    const state = await readLocalOperatorAuthState(workspace);
    assert.ok(state && state.credentialsAcknowledged === !pending);
    const auth = materialFromState(state, undefined);
    assert.ok(auth.localOperatorConfigured && !auth.forceSso);
    assert.ok(
      !auth.verifyLocalSecret("wrong") && !auth.verifyPassword("wrong"),
    );
    const envelope = await readFirstRunEnvelope(workspace);
    const location = join(workspace, ".service-lasso");
    assert.equal(
      (await stat(join(location, "local-operator-auth.json"))).mode & 0o777,
      0o600,
    );
    const path = join(location, "local-operator-first-run.json");
    if (pending) {
      assert.ok(envelope && envelope.username === "local-operator");
      assert.equal((await stat(path)).mode & 0o777, 0o600);
      assert.ok(
        auth.verifyLocalSecret(envelope.token) &&
          auth.verifyPassword(envelope.password),
      );
      assert.ok(
        !auth.verifyLocalSecret(envelope.password) &&
          !auth.verifyPassword(envelope.token),
      );
      for (const file of [
        "native-state/state.json",
        "secretsbroker/store.json",
        "local-operator-auth.json",
      ]) {
        const bytes = await readFile(join(location, file));
        assert.ok(
          !bytes.includes(envelope.token) && !bytes.includes(envelope.password),
          "private value escaped",
        );
      }
    } else {
      assert.ok(envelope === null);
      await assert.rejects(stat(path), { code: "ENOENT" });
    }
    passed = true;
  } finally {
    if (passed) await rm(root, { recursive: true, force: true });
    else console.error("Retained failed generated operator rehearsal", root);
  }
}
console.log(
  JSON.stringify({
    ok: true,
    generatedOnly: true,
    previousReader: true,
    acknowledgement: true,
    qualified: false,
  }),
);
