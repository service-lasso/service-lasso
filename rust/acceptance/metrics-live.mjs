import { readdir, writeFile, rename } from "node:fs/promises";
import { join } from "node:path";
import assert from "node:assert/strict";
import { Client } from "@modelcontextprotocol/sdk/client/index.js";
import { StreamableHTTPClientTransport } from "@modelcontextprotocol/sdk/client/streamableHttp.js";
import { randomBytes } from "node:crypto";
import { setTimeout as wait } from "node:timers/promises";
import { runSetupAcceptance } from "./setup.mjs";
let epoch, finished;
async function read(api, token, route = "/api/metrics", status = 200) {
  const response = await fetch(api + route, {
    headers: { authorization: "Bearer " + token },
    signal: AbortSignal.timeout(8000),
  });
  assert.equal(response.status, status);
  return response.json();
}
async function row(api, token) {
  const { services } = await read(api, token);
  const demo = services.find((s) => s.serviceId === "demo");
  assert.ok(demo);
  assert.equal(demo.process.command, null);
  assert.equal(demo.logs.current.logPath, null);
  assert.match(demo.provenance.epoch, /^[0-9a-f]{64}$/);
  epoch ??= demo.provenance.epoch;
  assert.equal(demo.provenance.epoch, epoch);
  return demo;
}
async function onInitialized({ api, observer, admin, operator, root }) {
  const pristine = async () =>
    assert.equal(
      (await read(api, observer, "/api/metrics", 503)).source.reason,
      "producer_uninitialized",
    );
  await pristine();
  const c = new Client({ name: "metrics-proof", version: "1.0.0" });
  try {
    await c.connect(
      new StreamableHTTPClientTransport(new URL("/api/mcp", api), {
        requestInit: { headers: { authorization: "Bearer " + operator } },
      }),
    );
    async function execute(action, serviceId = "demo") {
      const call = async (args) =>
        (
          await c.callTool({
            name: "service_lasso_" + action,
            arguments: { serviceId, ...args },
          })
        ).structuredContent;
      const preview = await call({ confirmationTtlSeconds: 30 });
      assert.equal(preview.status, "preflight");
      if (action === "start_service" && serviceId === "demo") await pristine();
      const args = {
        execute: true,
        confirmationId: preview.confirmation.id,
        confirmationPhrase: preview.confirmation.confirmationPhrase,
        idempotencyKey: randomBytes(32).toString("hex"),
      };
      assert.equal((await call(args)).status, "succeeded");
      assert.equal((await call(args)).status, "replayed");
    }
    await execute("start_service");
    await wait(150);
    const first = await row(api, observer);
    assert.equal(first.process.launchCount, 1);
    assert.equal(first.process.running, true);
    assert.equal(first.logs.current.stdoutLines, 2);
    assert.equal(first.logs.current.stderrLines, 1);
    assert.equal(first.logs.current.combinedEntries, 3);
    await execute("restart_service");
    await wait(150);
    await execute("stop_service");
    finished = await row(api, admin);
    assert.equal(finished.process.launchCount, 2);
    assert.equal(finished.process.stopCount, 2);
    assert.equal(finished.process.restartCount, 1);
    assert.equal(finished.process.running, false);
    assert.ok(
      finished.process.totalRunDurationMs >= finished.process.lastRunDurationMs,
    );
    assert.equal(finished.logs.current.combinedEntries, 3);
    assert.deepEqual(await row(api, observer), finished);
    assert.equal(
      (await read(api, observer, "/api/operator/inbox/counts")).inbox.counts
        .total,
      0,
    );
    async function endRun(id, code) {
      const dir = join(root, ".service-lasso/native-state/services/run", id);
      const runs = (await readdir(dir)).filter((s) => /^[a-f0-9]{64}$/.test(s));
      assert.equal(runs.length, 1);
      const file = join(dir, runs[0], "end-run");
      await writeFile(file + ".pending", String(code), { flag: "wx" });
      await rename(file + ".pending", file);
      for (let i = 0; i < 100; i++) {
        await wait(100);
        const response = await fetch(api + "/api/metrics", {
          headers: { authorization: "Bearer " + observer },
          signal: AbortSignal.timeout(5000),
        });
        if (response.status === 503) continue;
        assert.equal(response.status, 200);
        const m = (await response.json()).services.find(
          (s) => s.serviceId === id,
        );
        if (code === 0 && m.process.exitCount === 1) {
          assert.equal(m.process.running, false);
          assert.equal(m.process.lastTermination, "exited");
          assert.equal(m.logs.current.stderrLines, 1);
          assert.equal(m.logs.current.combinedEntries, 2);
          return;
        }
        if (code !== 0 && m.process.restartCount === 1) {
          assert.equal(m.process.crashCount, 1);
          assert.equal(m.process.launchCount, 2);
          assert.equal(m.process.running, true);
          return;
        }
      }
      assert.fail("missing service terminal observation " + id);
    }
    await execute("start_service", "oneshot");
    await endRun("oneshot", 0);
    await execute("stop_service", "oneshot");
    await execute("start_service", "worker");
    await endRun("database", 7);
    await endRun("worker", 7);
    await execute("stop_service", "worker");
  } finally {
    await c.close();
  }
}
async function onRestart({ api, observer }) {
  assert.deepEqual(await row(api, observer), finished);
}
const result = await runSetupAcceptance(process.argv[2], {
  onInitialized,
  onRestart,
  metricsTrial: true,
});
assert.ok(result.ok && result.hooks.initialized && result.hooks.restart);
console.log(
  "PASS protected metrics, real output/EOF, guarded replay, dependency and worker crash recovery, clean restart and owner interruption",
);
