// A successful setup record cannot substitute for a live Broker probe.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFile, writeFile, readdir, mkdir } from "node:fs/promises";
import { join } from "node:path";
import { runSetupAcceptance } from "./setup.mjs";

const bin = process.argv[2];
let effects,
  checked = false,
  restarted = false;
const payload = { confirm: true, params: { slot: 1 }, payload: { slot: 2 } };
async function submit({ api, admin }, key, status, scheduled = false) {
  const path = scheduled
    ? "/api/native/v3/workflows/services/demo/actions/plain/runs"
    : "/api/services/demo/actions/capture/runs";
  const r = await fetch(api + path, {
    method: "POST",
    headers: {
      authorization: "Bearer " + admin,
      "content-type": "application/json",
      "idempotency-key": key,
    },
    body: JSON.stringify(
      scheduled
        ? { confirm: true, scheduleId: "fast", params: { slot: 7 } }
        : payload,
    ),
    signal: AbortSignal.timeout(15000),
  });
  const raw = await r.text();
  assert.ok(![admin, "PRIVATE_COMMAND", bin].some((x) => raw.includes(x)));
  if (r.status !== status) console.error("unexpected status", key, r.status);
  assert.equal(r.status, status, key);
  if (status === 200) assert.equal(JSON.parse(raw).run.exitCode, 0);
}
async function operator({ api, admin }, path, body) {
  const r = await fetch(api + "/api/operator/v2/" + path, {
    method: body ? "POST" : "GET",
    headers: {
      authorization: "Bearer " + admin,
      "content-type": "application/json",
    },
    body: JSON.stringify(body),
    signal: AbortSignal.timeout(15000),
  });
  assert.equal(r.status, 200, path);
  const text = await r.text();
  assert.ok(![admin, root, bin].some((x) => text.includes(x)));
  return JSON.parse(text).data;
}
async function until(fn) {
  for (let i = 0; i < 200; i++) {
    if (await fn()) return;
    await new Promise((resolve) => setTimeout(resolve, 40));
  }
  throw Error("effect did not settle");
}
let root;
const result = await runSetupAcceptance(bin, {
  async onCatalog(ctx) {
    root = ctx.root;
    const path = join(ctx.catalog, "demo/service.json");
    const demo = JSON.parse(await readFile(path));
    const base = {
      mode: "command",
      requiresConfirmation: true,
      timeoutSeconds: 15,
      nativeSubcommandsSha256: createHash("sha256")
        .update(await readFile(demo.executable))
        .digest("hex"),
    };
    demo.actions = {
      capture: {
        ...base,
        args: ["command-receipt"],
        payload: {
          inline: true,
          references: true,
          allowMixed: true,
          recordInlineFields: ["slot"],
        },
      },
      plain: {
        ...base,
        args: ["recurring-receipt"],
        schedules: {
          fast: {
            enabled: true,
            parameters: { slot: 7 },
            cron: "*/2 * * * * *",
          },
        },
      },
    };
    const executable = demo.executable;
    const setup = {
      nativeSubcommandsSha256: base.nativeSubcommandsSha256,
      steps: {
        prepare: { executable, args: ["broker-step"], outputs: ["data/first"] },
        second: {
          executable,
          args: ["task-next"],
          outputs: ["data/effects"],
          depend_on: ["prepare"],
          rerun: "always",
        },
      },
    };
    await mkdir(join(ctx.catalog, "setup"));
    await writeFile(
      join(ctx.catalog, "setup/service.json"),
      JSON.stringify({ id: "setup", name: "Setup", executable, setup }),
    );
    await writeFile(path, JSON.stringify(demo));
  },
  async onInitialized(ctx) {
    await submit(ctx, "live", 200);
    const dir = join(root, ".service-lasso/native-state/services/run/demo");
    const entries = (await readdir(dir)).filter((x) =>
      /^[a-f0-9]{64}$/.test(x),
    );
    assert.equal(entries.length, 1);
    effects = join(dir, entries[0], "data/effects");
    assert.equal(await readFile(effects, "utf8"), "effect\n");
    const base = "services/setup/";
    const form = await operator(ctx, base + "setup-form");
    const plan = await operator(ctx, base + "preview", {
      actionId: "setup_step_run",
      definitionRevision: form.definitionRevision,
      expectedRevision: form.definitionRevision,
      input: {
        stepId: "second",
        values: {},
        includeManual: false,
        force: false,
      },
    });
    const { operation } = await operator(ctx, base + "execute", {
      planId: plan.planId,
      expectedRevision: plan.expectedRevision,
      confirmationId: plan.confirmation.id,
      confirmationResponse: plan.confirmation.phraseKey,
      idempotencyKey: "setup-loss",
    });
    const setupDir = join(
      root,
      ".service-lasso/native-state/services/run/setup",
    );
    const versions = (await readdir(setupDir)).filter((x) =>
      /^[a-f0-9]{64}$/.test(x),
    );
    assert.equal(versions.length, 1);
    const data = join(setupDir, versions[0], "data");
    await until(async () => (await readdir(data)).includes("first"));
    await ctx.stopBroker();
    try {
      await writeFile(join(data, "proceed"), "ok");
      await until(async () => {
        const r = await operator(ctx, "operations/" + operation.operationId);
        if (r.operation.outcome === null) return false;
        assert.equal(r.operation.status, "failed");
        return true;
      });
      assert.ok(!(await readdir(data)).includes("effects"));
      await submit(ctx, "lost", 409);
      await submit(ctx, "pending", 409, true);
      assert.equal(await readFile(effects, "utf8"), "effect\n");
      assert.ok(
        !(await readdir(join(dir, entries[0], "data"))).includes("recurring"),
      );
      checked = true;
    } finally {
      await ctx.startBroker();
    }
  },
  async onRestart(ctx) {
    await submit(ctx, "live", 200);
    assert.equal(await readFile(effects, "utf8"), "effect\n");
    await submit(ctx, "restored", 200);
    assert.equal(await readFile(effects, "utf8"), "effect\neffect\n");
    restarted = true;
  },
});
assert.ok(result.ok && checked && restarted, result.failures?.join(","));
console.log(
  JSON.stringify({
    ok: true,
    liveEffects: 2,
    secondStepDenied: true,
    offlineDenied: true,
    replay: true,
    scheduleDenied: true,
  }),
);
