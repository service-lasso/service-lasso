import assert from "node:assert/strict";
import { createHash, randomBytes } from "node:crypto";
import { spawnSync } from "node:child_process";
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
import { fixture } from "./http-fixtures.mjs";
const bin = resolve(process.argv[2]),
  tool = (name) =>
    join(bin, name + (process.platform === "win32" ? ".exe" : ""));
const root = await mkdtemp(join(tmpdir(), "service-reload-")),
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
  args: ["sleep"],
  actions: {
    reload: { ...command, args: ["task-next"], requiredState: "running" },
  },
};
const setup = { id: "setup", name: "Missing", executable, args: ["sleep"] };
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
try {
  assert.equal(
    spawnSync(tool("state-fixture"), [work, "create"], { env, timeout: 10000 })
      .status,
    0,
  );
  for (const m of [
    demo,
    { ...demo, id: "typed" },
    setup,
    {
      ...demo,
      id: "waiting",
      args: ["exit-on-marker"],
      actions: { reload: { ...command, args: ["sleep"] } },
    },
  ]) {
    await mkdir(join(catalog, m.id), { recursive: true });
    await writeFile(join(catalog, m.id, "service.json"), JSON.stringify(m));
  }
  await start();
  const base = services + "demo/",
    execute = base + "execute";
  const actionId = "service_reload";
  const { buildOperatorV2LifecycleAvailabilityFromActions: reference } =
    await import("../../dist/server/operator-v2.js");
  const grant = async (id = "demo") => {
    const data = await call(services + id + "/lifecycle-availability", 200);
    const binding = data.mutationBindings.find(
      (row) => row.actionId === actionId,
    );
    assert.deepEqual(
      binding.availability,
      data.capabilities.find((row) => row.id === actionId).availability,
    );
    const ref = reference(
      id,
      data.definitionRevision,
      data.generation,
      data.modelEpoch,
      {
        reload: {
          available: binding.availability.available,
          reasonCode:
            id === "setup"
              ? "reload_action_not_declared"
              : "service_not_running",
        },
      },
    );
    assert.deepEqual(
      binding,
      ref.mutationBindings.find((row) => row.actionId === actionId),
    );
    assert.deepEqual(
      data.capabilities.find((row) => row.id === actionId),
      ref.capabilities.find((row) => row.id === actionId),
    );
    return { ...binding, definitionRevision: data.definitionRevision };
  };
  const lifecycle = async (action, id = "demo") => {
    const r = await fetch(api + "/api/services/" + id + "/" + action, {
      method: "POST",
      headers: {
        authorization: "Bearer " + admin,
        "content-type": "application/json",
      },
      body: JSON.stringify({ confirm: true }),
    });
    assert.equal(r.status, 200);
    return (await r.json()).state;
  };
  const pid = async () => {
    const r = await fetch(api + "/api/dashboard/services/demo", {
      headers: { authorization: "Bearer " + admin },
    });
    return (await r.json()).service.runtimeHealth.pid;
  };
  const preview = async () => {
    const { expectedRevision, definitionRevision, availability } =
      await grant();
    assert.equal(availability.available, true, availability.reasonCode);
    const b = { actionId, expectedRevision, definitionRevision, input: {} };
    await call(base + "preview", 403, b, observer);
    await call(base + "preview", 400, { ...b, input: { action: "restart" } });
    await call(base + "preview", 409, { ...b, expectedRevision: "stale" });
    const plan = await call(base + "preview", 200, b);
    assert.deepEqual(plan.effects, ["reload_runtime"]);
    assert.deepEqual(plan.targets, ["demo"]);
    return {
      planId: plan.planId,
      expectedRevision,
      confirmationId: plan.confirmation.id,
      confirmationResponse: plan.confirmation.phraseKey,
      idempotencyKey: "reload-once",
    };
  };
  assert.equal(
    (await grant("setup")).availability.reasonCode,
    "dependency_blocked",
  );
  assert.equal((await grant()).availability.reasonCode, "dependency_blocked");
  await lifecycle("start");
  const drift = await preview();
  const declaration = join(catalog, "demo", "service.json");
  await writeFile(declaration, JSON.stringify({ ...demo, name: "changed" }));
  await call(execute, 409, drift);
  await writeFile(declaration, JSON.stringify(demo));
  const stale = await preview();
  await lifecycle("stop");
  await call(execute, 409, stale);
  const live = await lifecycle("start");
  assert.equal(await pid(), live.pid);
  const login = await fetch(api + "/api/runtime/auth/local", {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ method: "token", token: admin }),
  });
  assert.equal(login.status, 200);
  const other = (await login.json()).session.token;
  const proof = await preview();
  assert.equal(stale.expectedRevision, proof.expectedRevision);
  await call(execute, 409, stale);
  await call(execute, 409, { ...proof, confirmationResponse: "wrong" });
  await call(execute, 409, proof, other);
  const runs = join(work, ".service-lasso/native-state/services/run/demo");
  const ids = (await readdir(runs)).filter((n) => /^[a-f0-9]{64}$/.test(n));
  assert.equal(ids.length, 1);
  const data = join(runs, ids[0], "data");
  await writeFile(join(data, "first"), "ok");
  const accepted = await call(execute, 200, proof);
  assert.equal(accepted.operation.actionId, actionId);
  const completed = await terminal(accepted.operation, "succeeded");
  assert.equal(await pid(), live.pid);
  assert.deepEqual((await call(execute, 200, proof)).operation, completed);
  assert.equal(await readFile(join(data, "effects"), "utf8"), "x");
  await lifecycle("stop");
  await lifecycle("start", "typed");
  const typedRuns = join(work, ".service-lasso/native-state/services/run/typed");
  const typedIds = (await readdir(typedRuns)).filter((n) => /^[a-f0-9]{64}$/.test(n));
  assert.equal(typedIds.length, 1);
  const typedData = join(typedRuns, typedIds[0], "data");
  await writeFile(join(typedData, "first"), "ok");
  assert.ok(process.env.RELOAD_PROBE && /^[a-f0-9]{64}$/.test(process.env.RELOAD_PROBE_SHA256 ?? ""));
  assert.equal(createHash("sha256").update(await readFile(process.env.RELOAD_PROBE)).digest("hex"), process.env.RELOAD_PROBE_SHA256);
  const typed = spawnSync(process.env.RELOAD_PROBE, [], { env: { ...env, RELOAD_TEST_ORIGIN: api, RELOAD_TEST_TOKEN: admin, RELOAD_TEST_SERVICE: "typed" }, encoding: "utf8", timeout: 30000 });
  assert.equal(typed.status, 0, typed.stderr);
  assert.equal(await readFile(join(typedData, "effects"), "utf8"), "x");
  await lifecycle("stop", "typed");
  await lifecycle("start", "waiting");
  const waiting = await grant("waiting");
  const held = services + "waiting/";
  const plan = await call(held + "preview", 200, {
    actionId,
    definitionRevision: waiting.definitionRevision,
    expectedRevision: waiting.expectedRevision,
    input: {},
  });
  const hold = {
    planId: plan.planId,
    expectedRevision: plan.expectedRevision,
    confirmationId: plan.confirmation.id,
    confirmationResponse: plan.confirmation.phraseKey,
    idempotencyKey: "reload-lost",
  };
  const active = await call(held + "execute", 200, hold);
  assert.equal(active.operation.status, "running");
  assert.equal(active.operation.cancellationSupported, false);
  assert.equal(
    (await call(ops + active.operation.operationId + "/cancel", 200, {}))
      .status,
    "too_late",
  );
  const waitingRuns = join(work, ".service-lasso/native-state/services/run/waiting");
  const waitingIds = (await readdir(waitingRuns)).filter((n) => /^[a-f0-9]{64}$/.test(n));
  assert.equal(waitingIds.length, 1);
  const waitingData = join(waitingRuns, waitingIds[0], "data");
  await writeFile(join(waitingData, "owner-exit"), "exit");
  const cancelled = await terminal(active.operation, "cancelled");
  assert.equal(await readFile(join(waitingData, "owner-exited"), "utf8"), "observed");
  assert.deepEqual(
    (await call(held + "execute", 200, hold)).operation,
    cancelled,
  );
  assert.equal(await child.close(), true);
  child = null;
  await start();
  assert.deepEqual(
    (await call(held + "execute", 200, hold)).operation,
    cancelled,
  );
  assert.deepEqual((await call(execute, 200, proof)).operation, completed);
  assert.equal(await readFile(join(data, "effects"), "utf8"), "x");
  assert.equal(await child.close(), true);
  child = null;
  done = true;
} finally {
  if (child) await child.close();
  if (done) await rm(root, { recursive: true, force: true });
  else console.error("retained generated reload root", root);
}
console.log(
  JSON.stringify({
    ok: true,
    reload: true,
    ownerPreserved: true,
    replay: true,
    qualified: false,
  }),
);
