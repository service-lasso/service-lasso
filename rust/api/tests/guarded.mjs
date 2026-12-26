// Generated identities, no external accounts. Real SDK over ephemeral loopback.
import assert from "node:assert/strict";
import { spawn, execFileSync } from "node:child_process";
import { createHash, randomBytes } from "node:crypto";
import { once } from "node:events";
import {
  mkdir,
  mkdtemp,
  writeFile,
  rm,
  readdir,
  readFile,
} from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, resolve, toNamespacedPath } from "node:path";
import { createInterface } from "node:readline";
import { Client } from "./evidence.mjs";
import { StreamableHTTPClientTransport } from "@modelcontextprotocol/sdk/client/streamableHttp.js";
import { getServiceLassoMcpCapabilities } from "../../../dist/runtime/operator/mcp.js";

const witnessed = new Set();
const bin = resolve(process.argv[2]),
  key = () => randomBytes(32).toString("hex");
const root = await mkdtemp(join(tmpdir(), "guarded-"));
const work = join(root, "work"),
  catalog = join(root, "services");
const admin = key(),
  reader = key(),
  updatesToken = key(),
  runtimeToken = key(),
  operator = key(),
  config = key(),
  observer = key();
const env = {
  PATH: "",
  SERVICE_LASSO_API_TOKEN: admin,
  LASSO_OBSERVER_TOKEN: observer,
  LASSO_MCP_READ_TOKEN: reader,
  LASSO_MCP_LIFECYCLE_TOKEN: operator,
  LASSO_MCP_CONFIG_TOKEN: config,
  LASSO_MCP_UPDATE_TOKEN: updatesToken,
  LASSO_MCP_RUNTIME_TOKEN: runtimeToken,
};
const prefix = "service_lasso_",
  serviceId = "demo";
const descriptors = getServiceLassoMcpCapabilities({
  version: "0.1.0",
  workspaceRoot: work,
  discovered: [],
  mcpOperatingMode: "guarded",
  guardedActionFacade: {},
}).tools;
const privateInputs = [
  updatesToken,
  runtimeToken,
  admin,
  reader,
  operator,
  config,
  observer,
];
const clean = (value) => {
  const text = JSON.stringify(value);
  for (const hidden of privateInputs)
    assert.ok(!text.includes(hidden), "private input in output");
};
async function session(run, identity = operator) {
  const child = spawn(
    join(bin, "lasso-gateway"),
    [
      work,
      catalog,
      join(bin, "lasso-process-custodian"),
      join(bin, "lasso-api"),
    ],
    {
      cwd: root,
      env: { ...env, LASSO_MCP_LIFECYCLE_TOKEN: identity },
      stdio: ["pipe", "pipe", "inherit"],
    },
  );
  const exited = once(child, "exit");
  const clients = [];
  try {
    const [line] = await Promise.race([
      once(createInterface({ input: child.stdout }), "line", {
        signal: AbortSignal.timeout(10000),
      }),
      exited.then(() => {
        throw new Error("gateway exited before readiness");
      }),
    ]);
    const url = new URL("/api/mcp", JSON.parse(line).api);
    assert.equal(url.hostname, "127.0.0.1");
    async function connect(token, expected) {
      const c = new Client({ name: "guarded", version: "1.0.0" });
      clients.push(c);
      await c.connect(
        new StreamableHTTPClientTransport(url, {
          requestInit: { headers: { authorization: "Bearer " + token } },
        }),
      );
      const { tools } = await c.listTools();
      if (expected) {
        assert.deepEqual(
          tools.map((t) => t.name).sort(),
          expected.map((n) => prefix + n).sort(),
        );
        for (const tool of tools) {
          const ref = descriptors.find((d) => d.name === tool.name);
          assert.ok(ref);
          for (const field of [
            "inputSchema",
            "outputSchema",
            "annotations",
            "title",
            "description",
          ])
            assert.deepEqual(
              tool[field],
              JSON.parse(JSON.stringify(ref[field])),
            );
        }
        assert.deepEqual((await c.listResources()).resources, []);
      }
      return async (name, args = {}, deny = false) => {
        const response = await c.callTool({
          name: prefix + name,
          arguments: args,
        });
        clean(response);
        assert.equal(Boolean(response.isError), deny, name);
        return response.structuredContent;
      };
    }
    const inspect = ["operation_status", "list_operations", "cancel_operation"];
    const op = await connect(identity, [
      ...inspect,
      "start_service",
      "stop_service",
      "restart_service",
      "reload_runtime",
    ]);
    const maint = await connect(config, [
      ...inspect,
      "configure_service",
      "install_service",
      "set_autostart",
      "run_setup_step",
    ]);
    const runtime = await connect(runtimeToken, [
      ...inspect,
      "start_all",
      "stop_all",
    ]);
    const read = await connect(reader);
    const updates = await connect(updatesToken, [
      ...inspect,
      "check_updates",
      "download_update",
      "install_update",
    ]);
    await run({ op, maint, read, url, runtime, updates });
  } finally {
    await Promise.allSettled(clients.map((c) => c.close()));
    child.stdin.end();
    const timer = setTimeout(() => child.kill("SIGKILL"), 10000);
    try {
      assert.equal((await exited)[0], 0);
    } finally {
      clearTimeout(timer);
    }
  }
}
function checkPhrase(data, action) {
  assert.equal(data.confirmation.required, true);
  assert.deepEqual(data.preflight.effects, [action]);
  const prefix = "confirm " + action.replaceAll("_", "-") + " ";
  const phrase = data.confirmation.confirmationPhrase;
  assert.equal(phrase.length, prefix.length + 32);
  assert.ok(phrase.startsWith(prefix));
  assert.match(phrase.slice(prefix.length), /^[0-9a-f]{32}$/);
}
async function plan(call, action, ttl = 30, serviceId = "demo", extra = {}) {
  const data = await call(action, { serviceId, confirmationTtlSeconds: ttl, ...extra });
  checkPhrase(data, {
    install_service: "service_install",
    configure_service: "service_configure",
    start_service: "service_start",
    stop_service: "service_stop",
    restart_service: "service_restart",
    download_update: "update_download",
    install_update: "update_install",
  }[action]);
  assert.equal(data.status, "preflight");
  assert.equal(data.confirmation.status, "pending");
  assert.equal(data.safety.mutating, false);
  assert.deepEqual(data.preflight.targets, [serviceId]);
  const args = {
    ...extra,
    execute: true,
    serviceId,
    confirmationId: data.confirmation.id,
    confirmationPhrase: data.confirmation.confirmationPhrase,
    idempotencyKey: key(),
  };
  privateInputs.push(args.confirmationPhrase, args.idempotencyKey);
  return args;
}
// Seed the normal offline receipt layout with a generated, non-running payload.
// A verified cache hit is required. The fake release must never be fetched.
async function catalogFixture() {
  const hash = (data) => createHash("sha256").update(data).digest("hex");
  const data = "local SDK installation fixture";
  const sha256 = hash(data);
  const source = { type: "github-release", repo: "fixture/catalog", tag: "v1" };
  const platform = {
    assetName: "test.zip",
    archiveType: "zip",
    command: "fixture",
    sha256,
  };
  const selection = {
    service_id: "pinned",
    version: "1",
    host: { platform: process.platform, arch: process.arch },
    platform_key: "default",
    repo: source.repo,
    tag: source.tag,
    asset_name: platform.assetName,
    archive_type: "zip",
    asset_url: null,
    sha256,
    checksum_asset: null,
    command: "fixture",
    args: [],
  };
  const next = "new fixture data";
  const candidate = { tag: "v2", sha256: hash(next) };
  await seed(selection, data);
  await seed({ ...selection, ...candidate }, next);
  async function seed(selection, data) {
    const sha256 = hash(data);
    const active = toNamespacedPath(
      join(
        work,
        ".service-lasso",
        "native-state",
        "services",
        "artifacts",
        hash(JSON.stringify(selection)),
      ),
    );
    const payload = join(active, "payload");
    await mkdir(payload, { recursive: true, mode: 0o700 });
    await writeFile(join(payload, "fixture"), data, { mode: 0o600 });
    await writeFile(
      join(active, "receipt.json"),
      JSON.stringify({
        selection,
        sha256,
        size: data.length,
        root: payload,
        command: join(payload, "fixture"),
        args: [],
        reused: false,
        files: { fixture: sha256 },
      }),
    );
  }
  await mkdir(join(catalog, "pinned"), { recursive: true });
  await writeFile(
    join(catalog, "pinned", "service.json"),
    JSON.stringify({
      id: "pinned",
      name: "Pinned",
      enabled: false,
      updates: { mode: "install", track: "v2", candidate },
      version: "1",
      artifact: { kind: "archive", source, platforms: { default: platform } },
    }),
  );
}
let start, first, id, install, installed;
try {
  await writeFile(join(root,"UPDATE-HTTP-FIXTURE"),"generated-update-http-v1\n");
  execFileSync(join(bin,"examples/update-http-fixture"),[work],{stdio:"inherit"});
  await catalogFixture();
  await mkdir(join(catalog, serviceId), { recursive: true });
  await writeFile(
    join(catalog, serviceId, "service.json"),
    JSON.stringify({
      id: serviceId,
      name: "Demo",
      autostart: true,
      executable: join(bin, "lasso-process-fixture"),
      args: ["sleep"],
    }),
  );
  await session(async ({ op, maint, read, url }) => {
    await maint("install_service", { serviceId }, true);
    await assert.rejects(op("install_service", { serviceId: "pinned" }), {
      code: -32602,
    });
    await maint(
      "install_service",
      { serviceId: "pinned", url: "https://example.invalid" },
      true,
    );
    install = await plan(maint, "install_service", 30, "pinned");
    assert.equal(
      (await read("get_service", { serviceId: "pinned" })).service.lifecycle
        .installed,
      false,
    );
    installed = await maint("install_service", install);
    assert.equal(installed.status, "succeeded");
    assert.equal(installed.result.resultingState[0].installed, true);
    assert.equal(
      (await read("get_service", { serviceId: "pinned" })).service.lifecycle
        .installed,
      true,
    );
    await read("start_service", { serviceId, execute: true }, true);
    await assert.rejects(maint("start_service", { serviceId }));
    await assert.rejects(op("configure_service", { serviceId }));
    assert.equal(
      (
        await fetch(new URL("/api/services", url), {
          headers: { authorization: "Bearer " + operator },
        })
      ).status,
      401,
    );
    await op("start_service", { serviceId, execute: true }, true);
    await op("start_service", { serviceId, confirmationTtlSeconds: 0 }, true);
    const expired = await plan(op, "start_service", 1);
    await new Promise((resolve) => setTimeout(resolve, 1100));
    await op("start_service", expired, true);
    const stale = await plan(op, "start_service");
    const setup = await plan(maint, "configure_service");
    assert.equal((await maint("configure_service", setup)).status, "succeeded");
    await op("start_service", stale, true);
    start = await plan(op, "start_service");
    await op("stop_service", start, true);
    await op(
      "start_service",
      { ...start, confirmationPhrase: "wrong phrase" },
      true,
    );
    await op("start_service", { ...start, idempotencyKey: "short" }, true);
    await op("start_service", { ...start, extra: 1 }, true);
    first = await op("start_service", start);
    assert.equal(first.status, "succeeded");
    assert.equal(first.result.resultingState[0].running, true);
    await op("start_service", { ...start, idempotencyKey: key() }, true);
    const pid = async () =>
      (
        await (
          await fetch(new URL("/api/services", url), {
            headers: { authorization: "Bearer " + admin },
          })
        ).json()
      ).services[0].lifecycle.pid;
    const before = await pid();
    assert.equal((await op("start_service", start)).status, "replayed");
    assert.equal(await pid(), before);
    const restart = await plan(op, "restart_service");
    await op(
      "restart_service",
      { ...restart, idempotencyKey: start.idempotencyKey },
      true,
    );
    assert.equal((await op("restart_service", restart)).status, "succeeded");
    const after = await pid();
    assert.ok(
      Number.isInteger(before) && Number.isInteger(after) && before !== after,
    );
    const stop = await plan(op, "stop_service");
    assert.equal((await op("stop_service", stop)).status, "succeeded");
    const page = await op("list_operations", { limit: 1 });
    assert.deepEqual(page.pagination, { limit: 1, total: 3, nextCursor: "1" });
    assert.equal(
      (await op("list_operations", { cursor: "1" })).operations.length,
      2,
    );
    id = page.operations[0].operationId;
    const query = { operationId: id };
    assert.deepEqual(
      (await op("operation_status", query)).operation,
      page.operations[0],
    );
    assert.deepEqual((await op("cancel_operation", query)).cancellation, {
      result: "too_late",
      terminal: true,
    });
    await maint("operation_status", query, true);
    await op("list_operations", { includeAllActors: true }, true);
    await op("list_operations", { cursor: "01" }, true);
    await op("list_operations", { limit: 101 }, true);
  });
  await session(async ({ op, read, maint }) => {
    const retry = await maint("install_service", install);
    assert.equal(retry.status, "replayed");
    assert.deepEqual(retry.result, installed.result);
    const replay = await op("start_service", start);
    assert.equal(replay.status, "replayed");
    assert.deepEqual(replay.result, first.result);
    assert.equal(
      (await read("get_service", { serviceId })).service.lifecycle.running,
      false,
    );
    assert.equal(
      (await op("operation_status", { operationId: id })).operation.operationId,
      id,
    );
  });
  await session(async ({ op }) => {
    await op("start_service", start, true);
    await op("operation_status", { operationId: id }, true);
    assert.equal((await op("list_operations")).pagination.total, 0);
  }, key());
  let applyUpdate;
  const pinned = { serviceId: "pinned" };
  const newCheck = () => ({ ...pinned, execute: true, idempotencyKey: key() });
  async function submit(updates, tool, args) {
    const accepted = await updates(tool, args);
    assert.equal(
      accepted.contractVersion,
      "service-lasso-mcp-operation-accepted.v1",
    );
    assert.equal(accepted.accepted, true);
    assert.equal(accepted.operation.status, "queued");
    assert.equal(accepted.operation.cancellationSupported, true);
    assert.equal(accepted.operation.completedAt, null);
    return { operationId: accepted.operation.operationId };
  }
  async function completed(updates, tool, args) {
    const handle = await submit(updates, tool, args);
    for (let i = 0; i < 100; i++) {
      const { operation } = await updates("operation_status", handle);
      if (operation.status === "queued") {
        await new Promise((r) => setTimeout(r, 100));
        continue;
      }
      assert.equal(operation.status, "succeeded");
      assert.equal(operation.cancellationSupported, false);
      assert.deepEqual((await updates(tool, args)).operation, operation);
      assert.equal(
        (await updates("cancel_operation", handle)).cancellation.result,
        "too_late",
      );
      return;
    }
    assert.fail("update dispatch timed out");
  }
  async function cancelled(updates, maint, tool, args) {
    const handle = await submit(updates, tool, args);
    assert.equal(
      (await updates(tool, args)).operation.operationId,
      handle.operationId,
    );
    await updates("check_updates", newCheck(), true);
    await maint("cancel_operation", handle, true);
    await maint("operation_status", handle, true);
    const reply = await updates("cancel_operation", handle);
    assert.deepEqual(reply.cancellation, {
      result: "requested",
      terminal: true,
    });
    assert.equal(reply.operation.status, "cancelled");
    assert.equal(reply.safety.mutating, true);
    assert.equal(
      (await updates("cancel_operation", handle)).cancellation.result,
      "too_late",
    );
    assert.deepEqual((await updates(tool, args)).operation, reply.operation);
    witnessed.add(
      tool === "check_updates" ? "cancel-check" : "cancel-download",
    );
  }
  let lost;
  const interrupted = newCheck();
  await session(async ({ updates }) => {
    lost = await submit(updates, "check_updates", interrupted);
  });
  await session(async ({ updates, read, maint }) => {
    assert.equal(
      (await updates("operation_status", lost)).operation.status,
      "cancelled",
    );
    assert.equal(
      (await updates("check_updates", interrupted)).operation.status,
      "cancelled",
    );
    const initial = (await read("update_status", pinned)).services[0];
    assert.equal(initial.available, null);
    assert.equal(initial.lastCheck, null);
    witnessed.add("owner-loss");
    // A different durable operation advances the generation after admission.
    const update = newCheck();
    const staleHandle = await submit(updates, "check_updates", update);
    const configure = await plan(maint, "configure_service");
    assert.equal(
      (await maint("configure_service", configure)).status,
      "succeeded",
    );
    await new Promise((r) => setTimeout(r, 1300));
    assert.equal(
      (await updates("operation_status", staleHandle)).operation.status,
      "cancelled",
    );
    assert.equal(
      (await updates("check_updates", update)).operation.status,
      "cancelled",
    );
    await cancelled(updates, maint, "check_updates", newCheck());
    await new Promise((r) => setTimeout(r, 1200));
    const afterCancel = (await read("update_status", pinned)).services[0];
    assert.deepEqual(
      { ...afterCancel, updatedAt: null },
      { ...initial, updatedAt: null },
    );
  });
  await session(async ({ updates, read, maint }) => {
    await assert.rejects(maint("check_updates", pinned), { code: -32602 });
    await updates("download_update", pinned, true);
    const check = await updates("check_updates", pinned);
    assert.equal(check.confirmation.status, "not_required");
    assert.equal(check.confirmation.confirmationPhrase, undefined);
    const checkArgs = { ...pinned, execute: true, idempotencyKey: key() };
    privateInputs.push(checkArgs.idempotencyKey);
    await completed(updates, "check_updates", checkArgs);
    const state = async () => (await read("update_status", pinned)).services[0];
    assert.equal((await state()).available.tag, "v2");
    await updates("install_update", pinned, true);
    await cancelled(
      updates,
      maint,
      "download_update",
      await plan(updates, "download_update", 30, "pinned"),
    );
    await new Promise((r) => setTimeout(r, 1200));
    assert.equal((await state()).downloadedCandidate, null);
    const download = await plan(updates, "download_update", 30, "pinned");
    await updates(
      "download_update",
      { ...download, url: "https://example.invalid" },
      true,
    );
    await completed(updates, "download_update", download);
    assert.equal((await state()).downloadedCandidate.tag, "v2");
    applyUpdate = await plan(updates, "install_update", 30, "pinned", { force: true });
    await updates("install_update", {
      ...applyUpdate,
      confirmationPhrase: applyUpdate.confirmationPhrase.replace("update-install", "service-update_install"),
    }, true);
    await updates("install_update", { ...applyUpdate, force: false }, true);
    assert.equal(
      (await updates("install_update", applyUpdate)).status,
      "succeeded",
    );
    assert.equal((await state()).state, "installed");
  });
  await session(async ({ updates, read }) => {
    assert.equal(
      (await updates("install_update", applyUpdate)).status,
      "replayed",
    );
    assert.equal(
      (await read("update_status", pinned)).services[0].downloadedCandidate,
      null,
    );
    await updates("install_update", pinned, true);
    witnessed.add("install-replay");
  });
  async function runtimePlan(call, name, extra = {}, targets = ["demo"]) {
    const preview = await call(name, extra);
    checkPhrase(preview, name === "reload_runtime" ? "runtime_reload" : "runtime_" + name);
    assert.equal(preview.status, "preflight");
    assert.deepEqual(preview.preflight.targets, targets);
    const args = {
      ...extra,
      execute: true,
      confirmationId: preview.confirmation.id,
      confirmationPhrase: preview.confirmation.confirmationPhrase,
      idempotencyKey: key(),
    };
    privateInputs.push(args.confirmationPhrase, args.idempotencyKey);
    return args;
  }
  let batch, original;
  await session(async ({ runtime, op, maint, read }) => {
    await assert.rejects(op("start_all"), { code: -32602 });
    await assert.rejects(runtime("set_autostart", { autostart: true }), {
      code: -32602,
    });
    await runtime("start_all", { serviceId }, true);
    await maint("set_autostart", { autostart: "true" }, true);
    const stale = await runtimePlan(runtime, "start_all");
    const enable = await runtimePlan(
      maint,
      "set_autostart",
      { autostart: true },
      [],
    );
    await maint("set_autostart", { ...enable, autostart: false }, true);
    assert.equal((await maint("set_autostart", enable)).status, "succeeded");
    await runtime("start_all", stale, true);
    batch = await runtimePlan(runtime, "start_all");
    original = await runtime("start_all", batch);
    assert.equal(original.status, "succeeded");
    assert.equal(original.result.resultingState[0].running, true);
    const reload = await runtimePlan(op, "reload_runtime");
    assert.equal((await op("reload_runtime", reload)).status, "succeeded");
    const stop = await runtimePlan(runtime, "stop_all");
    const stopped = await runtime("stop_all", stop);
    assert.equal(stopped.status, "succeeded");
    assert.equal(stopped.result.resultingState[0].running, false);
    const replay = await runtime("start_all", batch);
    assert.equal(replay.status, "replayed");
    assert.deepEqual(replay.result, original.result);
    assert.equal(
      (await read("get_service", { serviceId })).service.lifecycle.running,
      false,
    );
  });
  await session(async ({ runtime, maint, read }) => {
    assert.equal(
      (await read("get_service", { serviceId })).service.lifecycle.running,
      true,
    );
    assert.deepEqual(
      (await runtime("start_all", batch)).result,
      original.result,
    );
    const disable = await runtimePlan(
      maint,
      "set_autostart",
      { autostart: false },
      [],
    );
    assert.equal((await maint("set_autostart", disable)).status, "succeeded");
  });
  await session(async ({ read }) => {
    assert.equal(
      (await read("get_service", { serviceId })).service.lifecycle.running,
      false,
    );
  });
  const executable = join(bin, "lasso-process-fixture");
  await mkdir(join(catalog, "setup"));
  await writeFile(
    join(catalog, "setup", "service.json"),
    JSON.stringify({
      id: "setup",
      name: "Setup",
      executable,
      args: ["sleep"],
      setup: {
        nativeSubcommandsSha256: createHash("sha256")
          .update(await readFile(executable))
          .digest("hex"),
        steps: {
          prepare: {
            executable,
            args: ["task-first"],
            outputs: ["data/first"],
          },
          finish: {
            executable,
            args: ["task-next"],
            depend_on: ["prepare"],
            outputs: ["data/effects"],
            rerun: "always",
          },
        },
      },
    }),
  );
  const step = { serviceId: "setup", stepId: "finish" };
  let invoke;
  await session(async ({ op, maint }) => {
    await assert.rejects(op("run_setup_step", step), { code: -32602 });
    await maint("run_setup_step", { ...step, stepId: "missing" }, true);
    await maint("run_setup_step", { ...step, args: ["other"] }, true);
    const preview = await maint("run_setup_step", step);
    checkPhrase(preview, "setup_step_run");
    assert.equal(preview.status, "preflight");
    invoke = {
      ...step,
      execute: true,
      confirmationId: preview.confirmation.id,
      confirmationPhrase: preview.confirmation.confirmationPhrase,
      idempotencyKey: key(),
    };
    privateInputs.push(invoke.confirmationPhrase, invoke.idempotencyKey);
    await maint("run_setup_step", { ...invoke, stepId: "prepare" }, true);
    assert.equal((await maint("run_setup_step", invoke)).status, "succeeded");
  });
  await session(async ({ maint }) => {
    assert.equal((await maint("run_setup_step", invoke)).status, "replayed");
    await maint("run_setup_step", { ...invoke, stepId: "prepare" }, true);
  });
  const outputs = (
    await readdir(work, { recursive: true, withFileTypes: true })
  ).filter((f) => f.name === "effects");
  assert.equal(outputs.length, 1);
  assert.equal(
    await readFile(join(outputs[0].parentPath, "effects"), "utf8"),
    "x",
  );
  for (const file of await readdir(work, {
    recursive: true,
    withFileTypes: true,
  })) {
    if (file.isFile())
      clean(await readFile(join(file.parentPath, file.name), "utf8"));
  }
  console.log(
    "PASS SDK confirmation, expiry, replay, scoped operations, identity change, restart, durable redaction",
  );
} finally {
  await rm(root, { recursive: true, force: true });
}

export const operationCases = [...witnessed].sort();
assert.deepEqual(operationCases, [
  "cancel-check",
  "cancel-download",
  "install-replay",
  "owner-loss",
]);
