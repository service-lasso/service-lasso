import assert from "node:assert/strict";
import { createHash, randomBytes } from "node:crypto";
import { spawn, spawnSync } from "node:child_process";
import {
  mkdtemp,
  mkdir,
  writeFile,
  readFile,
  rm,
  readdir,
} from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { once } from "node:events";
import { createInterface } from "node:readline";
import { request as post } from "node:http";
import { fixture, bounded } from "./http-fixtures.mjs";
const bin = resolve(process.argv[2]),
  tool = (name) =>
    join(bin, name + (process.platform === "win32" ? ".exe" : ""));
const root = await mkdtemp(join(tmpdir(), "selected-actions-")),
  work = join(root, "work"),
  catalog = join(root, "services");
const admin = randomBytes(32).toString("hex"),
  observer = randomBytes(32).toString("hex");
const env = {
  ...Object.fromEntries(
    ["SystemRoot", "TEMP", "TMP"]
      .filter((k) => process.env[k])
      .map((k) => [k, process.env[k]]),
  ),
  PATH: "",
  SERVICE_LASSO_API_TOKEN: admin,
  LASSO_OBSERVER_TOKEN: observer,
};
const executable = tool("lasso-process-fixture"),
  pin = createHash("sha256")
    .update(await readFile(executable))
    .digest("hex");
const command = {
  mode: "command",
  nativeSubcommandsSha256: pin,
  requiresConfirmation: true,
  args: ["task-first"],
  timeoutSeconds: 20,
};
const demo = {
  id: "demo",
  name: "Demo",
  executable,
  actions: {
    write: command,
    record: { ...command, args: ["task-next", "hold-after-sync"] },
    hold: { ...command, args: ["sleep"] },
    fail: { ...command, args: ["exit"] },
    revoked: { ...command, nativeSubcommandsSha256: "0".repeat(64) },
    denied: { ...command, permissions: ["service:configure"] },
    required: { ...command, payload: { inline: true, required: true } },
  },
};
const setup = {
  id: "setup",
  name: "Setup",
  executable,
  setup: {
    nativeSubcommandsSha256: pin,
    steps: {
      prepare: { executable, args: ["task-first"], outputs: ["data/first"] },
      finish: {
        executable,
        args: ["task-next"],
        depend_on: ["prepare"],
        outputs: ["data/effects"],
        rerun: "always",
      },
    },
  },
};
let child,
  api,
  done = false;
async function start() {
  child = fixture(
    tool("lasso-gateway"),
    [work, catalog, tool("lasso-process-custodian"), tool("lasso-api")],
    env,
  );
  api = await child.ready;
}
const services = "/api/operator/v2/services/",
  ops = "/api/operator/v2/operations/";
async function call(path, status, body, token = admin) {
  const response = await fetch(api + path, {
    method: body === undefined ? "GET" : "POST",
    headers: {
      ...(token ? { authorization: "Bearer " + token } : {}),
      ...(body ? { "content-type": "application/json" } : {}),
    },
    body: body && JSON.stringify(body),
    signal: AbortSignal.timeout(15000),
  });
  assert.equal(response.status, status, path);
  const text = await response.text();
  assert.ok(
    ![
      admin,
      observer,
      root,
      executable,
      pin,
      "task-first",
      "task-next",
      "private-note",
    ].some((s) => text.includes(s)),
  );
  return JSON.parse(text).data;
}
function request(form, name) {
  const step = !!form.steps;
  return {
    actionId: step ? "setup_step_run" : "declared_action_run",
    definitionRevision: form.definitionRevision,
    expectedRevision: form.definitionRevision,
    input: step
      ? { stepId: name, values: {}, includeManual: false, force: false }
      : { declaredActionId: name },
  };
}
async function preview(form, name) {
  const plan = await call(
    services + form.serviceId + "/preview",
    200,
    request(form, name),
  );
  assert.deepEqual(plan.targets, [form.serviceId]);
  assert.deepEqual(plan.effects, [
    form.steps ? "run_setup" : "run_declared_action",
  ]);
  return {
    planId: plan.planId,
    expectedRevision: plan.expectedRevision,
    confirmationId: plan.confirmation.id,
    confirmationResponse: plan.confirmation.phraseKey,
    idempotencyKey: "once-" + name,
  };
}
async function terminal(op, status) {
  for (let i = 0; i < 200; i++) {
    const result = (await call(ops + op.operationId, 200)).operation;
    if (result.outcome !== null) {
      assert.equal(result.status, status);
      return result;
    }
    await delay(30);
  }
  throw Error("operation did not settle");
}
async function data(id, filename) {
  const runs = join(work, ".service-lasso/native-state/services/run", id);
  const list = (await readdir(runs)).filter((name) =>
    /^[a-f0-9]{64}$/.test(name),
  );
  assert.equal(list.length, 1);
  return readFile(join(runs, list[0], "data", filename), "utf8");
}
try {
  assert.equal(
    spawnSync(tool("state-fixture"), [work, "create"], { env, timeout: 10000 })
      .status,
    0,
  );
  for (const m of [demo, setup]) {
    await mkdir(join(catalog, m.id), { recursive: true });
    await writeFile(join(catalog, m.id, "service.json"), JSON.stringify(m));
  }
  await start();
  const base = services + "demo/",
    execute = base + "execute";
  await call(base + "action-form", 401, undefined, null);
  const form = await call(base + "action-form", 200);
  const stepForm = await call(services + "setup/setup-form", 200);
  assert.equal(form.actions.length, 7);
  assert.ok(
    stepForm.steps.find((x) => x.stepId === "finish").availability.available,
  );
  for (const action of form.actions)
    assert.equal(
      action.availability.available,
      ["write", "hold", "fail", "record"].includes(action.actionId),
      action.actionId,
    );
  const input = request(form, "write");
  await call(base + "preview", 400, {
    ...input,
    input: { ...input.input, payload: { value: "private-note" } },
  });
  await call(base + "preview", 409, { ...input, expectedRevision: "old" });
  await call(base + "preview", 403, input, observer);
  for (const id of ["denied", "revoked", "required"])
    await call(base + "preview", 409, request(form, id));
  const step = request(stepForm, "finish");
  await call(services + "setup/preview", 400, {
    ...step,
    input: { ...step.input, force: true },
  });
  for (const [model, manifest, name] of [
    [form, demo, "write"],
    [stepForm, setup, "finish"],
  ]) {
    const file = join(catalog, manifest.id, "service.json");
    const before = await readFile(file);
    const stale = await preview(model, name);
    await writeFile(file, JSON.stringify({ ...manifest, name: "Changed" }));
    await call(services + manifest.id + "/execute", 409, stale);
    await writeFile(file, before);
    const runs = join(
      work,
      ".service-lasso/native-state/services/run",
      manifest.id,
    );
    const entries = await readdir(runs).catch((e) => {
      if (e.code !== "ENOENT") throw e;
      return [];
    });
    for (const entry of entries)
      for (const filename of ["first", "effects"]) {
        await assert.rejects(readFile(join(runs, entry, "data", filename)), {
          code: "ENOENT",
        });
      }
  }
  const approval = await preview(form, "write");
  await call(execute, 409, { ...approval, confirmationResponse: "wrong" });
  const login = await fetch(api + "/api/runtime/auth/local", {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ method: "token", token: admin }),
  });
  assert.equal(login.status, 200);
  const other = (await login.json()).session.token;
  await call(execute, 409, approval, other);
  const accepted = await call(execute, 200, approval);
  const completed = await terminal(accepted.operation, "succeeded");
  assert.equal(await data("demo", "first"), "ok");
  assert.deepEqual((await call(execute, 200, approval)).operation, completed);
  const failed = await call(execute, 200, await preview(form, "fail"));
  await terminal(failed.operation, "failed");
  const waiting = await call(execute, 200, await preview(form, "hold"));
  assert.equal(waiting.operation.cancellationSupported, true);
  const cancel = ops + waiting.operation.operationId + "/cancel";
  await call(cancel, 404, {}, other);
  await call(cancel, 400, { unexpected: true });
  assert.equal((await call(cancel, 200, {})).status, "requested");
  await terminal(waiting.operation, "cancelled");
  const stepProof = await preview(stepForm, "finish");
  const stepExecute = services + "setup/execute";
  const result = await call(stepExecute, 200, stepProof);
  await terminal(result.operation, "succeeded");
  assert.equal(await data("setup", "effects"), "x");
  assert.equal(await child.close(), true);
  child = null;
  await start();
  assert.deepEqual((await call(execute, 200, approval)).operation, completed);
  assert.deepEqual(await call(stepExecute, 200, stepProof), result);
  assert.equal(await data("setup", "effects"), "x");
  assert.equal(await child.close(), true);
  child = null;
  await lostReply();
  done = true;
} finally {
  if (child) await child.close();
  if (done) await rm(root, { recursive: true, force: true });
  else console.error("retained generated action root", root);
}
console.log(
  JSON.stringify({
    ok: true,
    command: true,
    setup: true,
    cancelled: true,
    restart: true,
    drift: true,
    lostReply: true,
    ownerLoss: true,
    qualified: false,
  }),
);

async function lostReply() {
  let lost;
  for (const crash of [true, false]) {
    const owner = spawn(
      tool("lasso-gateway"),
      [work, catalog, tool("lasso-process-custodian"), tool("lasso-api")],
      { env, stdio: "pipe" },
    );
    const closed = once(owner, "close");
    let error = "";
    owner.stderr.on("data", (b) => {
      error = (error + b).slice(-4096);
    });
    const lines = createInterface({ input: owner.stdout });
    try {
      const [line] = await bounded(once(lines, "line"), 20000, []);
      const url = new URL(JSON.parse(line).api);
      assert.equal(url.hostname, "127.0.0.1");
      assert.equal(url.protocol, "http:");
      api = url.origin;
      const path = services + "demo/execute";
      if (crash) {
        lost = await preview(
          await call(services + "demo/action-form", 200),
          "record",
        );
        const request = post(
          api + path,
          {
            method: "POST",
            headers: {
              authorization: "Bearer " + admin,
              "content-type": "application/json",
            },
          },
          (response) => response.destroy(),
        );
        request.on("error", () => {});
        request.end(JSON.stringify(lost));
        try {
          for (let i = 0; i < 200; i++) {
            try {
              if ((await data("demo", "effects")) === "x") break;
            } catch (e) {
              if (e.code !== "ENOENT") throw e;
            }
            await delay(30);
          }
          assert.equal(await data("demo", "effects"), "x");
        } finally {
          request.destroy();
        }
        assert.ok(owner.kill("SIGKILL"));
        const result = await bounded(closed, 10000, null);
        assert.ok(result && (result[1] === "SIGKILL" || result[0] > 0));
      } else {
        const op = (await call(path, 200, lost)).operation;
        assert.equal(op.status, "unknown_after_crash");
        assert.deepEqual(await terminal(op, "unknown_after_crash"), op);
        assert.deepEqual((await call(path, 200, lost)).operation, op);
        owner.stdin.end();
        const [code, signal] = await bounded(closed, 20000, []);
        assert.equal(signal, null);
        assert.equal(code, 1);
        assert.match(error, /command cleanup uncertain/);
        assert.equal(await data("demo", "effects"), "x");
      }
    } finally {
      lines.close();
      if (owner.exitCode === null && owner.signalCode === null)
        owner.kill("SIGKILL");
      assert.ok(await bounded(closed, 10000, null));
    }
  }
}
