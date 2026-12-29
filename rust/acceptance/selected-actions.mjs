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
    client: command,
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
      hold: { executable, args: ["sleep"], rerun: "always" },
      client: { executable, args: ["task-first"], outputs: ["data/first"], rerun: "always" },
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
  workerPid, recovered = 0,
  api,
  done = false;
async function start() {
  child = fixture(
    tool("lasso-gateway"),
    [work, catalog, tool("lasso-process-custodian"), tool("lasso-api")],
    env,
    {onEvent(event) { if (event.event === "ready" || event.event === "recovered") { workerPid = event.pid; if (event.event === "recovered") recovered++; } }},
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
  const text = await response.text();
  assert.equal(response.status, status, path);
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
async function preview(form, name, token = admin) {
  const plan = await call(
    services + form.serviceId + "/preview",
    200,
    request(form, name),
    token,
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
  assert.equal(form.actions.length, 8);
  assert.ok(
    stepForm.steps.find((x) => x.stepId === "finish").availability.available,
  );
  for (const action of form.actions)
    assert.equal(
      action.availability.available,
      ["write", "hold", "fail", "record", "client"].includes(action.actionId),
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
  const login = await fetch(api + "/api/runtime/auth/local", {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ method: "token", token: admin }),
  });
  assert.equal(login.status, 200);
  const other = (await login.json()).session.token;
  const approval = await preview(form, "write");
  await call(execute, 409, { ...approval, confirmationResponse: "wrong" });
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
  const stepCompleted = await terminal(result.operation, "succeeded");
  assert.equal(await data("setup", "effects"), "x");
  // Exercise the actual Rust TUI typed client against this owner.
  assert.ok(process.env.SELECTED_PROBE && /^[a-f0-9]{64}$/.test(process.env.SELECTED_PROBE_SHA256 ?? ""), "explicit Rust client probe and digest required");
  assert.equal(createHash("sha256").update(await readFile(process.env.SELECTED_PROBE)).digest("hex"), process.env.SELECTED_PROBE_SHA256);
  for (const [mode, service] of [["selected-action", "demo"], ["selected-setup", "setup"]]) {
    const probe = spawnSync(process.env.SELECTED_PROBE, [mode], {env:{...env, SELECTED_TEST_ORIGIN:api, SELECTED_TEST_ADMIN_TOKEN:admin, SELECTED_TEST_SERVICE:service, SELECTED_TEST_NAME:"client"}, encoding:"utf8", timeout:30000});
    assert.equal(probe.status, 0, `${mode}: ${probe.stderr} ${probe.stdout}`);
    assert.ok(probe.stdout.includes('"succeeded"'), probe.stdout);
    console.log(probe.stdout.trim());
  }
  // Revocation must stop the actual owner, not merely reject future reads.
  for (const [service, formPath, target] of [["demo", "action-form", "hold"], ["setup", "setup-form", "hold"]]) {
    const session = (await (await fetch(api + "/api/runtime/auth/local", {method:"POST", headers:{"content-type":"application/json"}, body:JSON.stringify({method:"token",token:admin})})).json()).session.token;
    const selectedForm = await call(services + service + "/" + formPath, 200, undefined, session);
    const approval = await preview(selectedForm, target, session);
    const accepted = await call(services + service + "/execute", 200, approval, session);
    assert.equal(accepted.operation.status, "running");
    await delay(300);
    await call("/api/runtime/auth/logout", 200, {}, session);
    let row;
    for (let i=0; i<300; i++) {
      const state = JSON.parse(await readFile(join(work, ".service-lasso/native-state/state.json"), "utf8"));
      row = Object.values(state.documents["operator-operations-v1"]).find(r => r.operation.operationId === accepted.operation.operationId);
      if (row?.operation.status !== "running") break;
      await delay(30);
    }
    assert.equal(row?.operation.status, "cancelled", `${service} revoked owner`);
  }
  if (process.platform === "linux") {
    for (const [service, formPath] of [["demo", "action-form"], ["setup", "setup-form"]]) {
      const selectedForm = await call(services + service + "/" + formPath, 200);
      const approval = await preview(selectedForm, "hold");
      approval.idempotencyKey = "worker-loss-" + service;
      const op = (await call(services + service + "/execute", 200, approval)).operation;
      assert.equal(op.status, "running");
      await delay(350);
      const before = recovered, ownedPid = workerPid;
      assert.ok(Number.isInteger(ownedPid) && ownedPid > 0);
      process.kill(ownedPid, "SIGKILL");
      for (let i=0; i<400 && recovered === before; i++) await delay(30);
      assert.ok(recovered > before, "policy owner must be fully replaced after cleanup");
      const state = JSON.parse(await readFile(join(work, ".service-lasso/native-state/state.json"), "utf8"));
      const record = Object.values(state.documents["operator-operations-v1"]).find(r => r.operation.operationId === op.operationId);
      assert.equal(record?.operation.status, "cancelled", "replacement must follow settled cancellation");
      await terminal(op, "cancelled");
    }
  }
  assert.equal(await child.close(), true);
  child = null;
  await start();
  assert.deepEqual((await call(execute, 200, approval)).operation, completed);
  assert.deepEqual((await call(stepExecute, 200, stepProof)).operation, stepCompleted);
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
  const previous = randomBytes(32);
  for (const crash of [true, false]) {
    const owner = spawn(
      tool("lasso-gateway"),
      [work, catalog, tool("lasso-process-custodian"), tool("lasso-api")],
      { env: { ...env, LASSO_SUPERVISED_HTTP: crash ? "start-v1" : "resume-v1" }, stdio: "pipe" },
    );
    owner.stdin.write(crash ? previous : Buffer.concat([randomBytes(32), previous]));
    const closed = once(owner, "close");
    let error = "";
    owner.stderr.on("data", (b) => {
      error = (error + b).slice(-4096);
    });
    const lines = createInterface({ input: owner.stdout });
    try {
      const [line] = await bounded(Promise.race([once(lines, "line"), closed.then(() => [])]), 20000, []);
      assert.ok(line, `gateway readiness failed: ${error}`);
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
        assert.ok(result && (result[1] === "SIGKILL" || (result[0] !== null && result[0] !== 0)));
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
