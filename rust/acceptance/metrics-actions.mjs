// Exercise independent pristine enrollments. Never seed or edit the producer.
import { readdir, readFile } from "node:fs/promises";
import { join } from "node:path";
import assert from "node:assert/strict";
import { randomBytes } from "node:crypto";
import { setTimeout as wait } from "node:timers/promises";
import { runSetupAcceptance } from "./setup.mjs";

const [bin, mode] = process.argv.slice(2);
assert.ok(["command", "workflow"].includes(mode));
const workflow = mode === "workflow";
const prefix = "/api/native/v3/workflows/";
const route = workflow
  ? prefix + "services/demo/actions/serial/runs"
  : "/api/services/demo/actions/first/runs";
const key = randomBytes(24).toString("hex");
let first,
  epoch,
  root,
  checkpoint = "admission";
async function trial({ api, observer, admin, root: initial }) {
  const call = async (path, token, status, post = false) => {
    const result = await fetch(api + path, {
      method: post ? "POST" : "GET",
      headers: {
        authorization: "Bearer " + token,
        ...(post
          ? { "Idempotency-Key": key, "Content-Type": "application/json" }
          : {}),
      },
      body: post ? '{"confirm":true}' : undefined,
      signal: AbortSignal.timeout(30000),
      redirect: "error",
    });
    assert.equal(result.status, status);
    return result.json();
  };
  const submit = () => call(route, admin, workflow ? 202 : 200, true);
  if (initial) {
    root = initial;
    checkpoint = "observer refusal";
    await call(route, observer, 403, true);
    assert.equal(
      (await call("/api/metrics", observer, 503)).source.reason,
      "producer_uninitialized",
    );
    checkpoint = "first effect";
    first = await submit();
    if (workflow) {
      assert.ok(first.runId);
      for (let attempt = 0; attempt < 200; attempt++) {
        const state = await call(prefix + first.runId, admin, 200);
        if (state.status === "succeeded") break;
        assert.ok(
          ["pending", "running"].includes(state.status) && attempt < 199,
        );
        await wait(50);
      }
    } else assert.ok(first.ok && first.run.exitCode === 0);
  }
  checkpoint = initial ? "replay" : "reopen";
  const replay = await submit();
  if (workflow) assert.equal(replay.runId, first.runId);
  else assert.deepEqual(replay, first);
  const path = join(root, ".service-lasso/native-state/services/run/demo");
  const dirs = (await readdir(path)).filter((name) =>
    /^[a-f0-9]{64}$/.test(name),
  );
  assert.equal(dirs.length, 1);
  assert.equal(
    await readFile(
      join(path, dirs[0], "data", workflow ? "effects" : "first"),
      "utf8",
    ),
    workflow ? "x" : "ok",
  );
  checkpoint = "metrics";
  const metrics = await call("/api/metrics", observer, 200);
  assert.equal(metrics.services.length, 1);
  const [row] = metrics.services;
  assert.equal(row.serviceId, "demo");
  assert.equal(row.provenance.source, "native-lifetime-v1");
  assert.match(row.provenance.epoch, /^[0-9a-f]{64}$/);
  epoch ??= row.provenance.epoch;
  assert.equal(epoch, row.provenance.epoch);
  assert.equal(row.process.launchCount, 0);
  assert.equal(row.process.stopCount, 0);
  assert.equal(row.process.running, false);
  checkpoint = "teardown";
}
const out = await runSetupAcceptance(bin, {
  onInitialized: trial,
  onRestart: trial,
  actionTrial: true,
});
assert.ok(
  out.ok && out.hooks.initialized && out.hooks.restart,
  mode + " " + checkpoint + " " + out.failures?.[0],
);
console.log(
  "PASS",
  mode,
  "first durable effect, real output, replay, metrics and restart",
);
