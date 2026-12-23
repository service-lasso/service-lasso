// Generated identities, no external accounts. Real SDK over ephemeral loopback.
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { randomBytes } from "node:crypto";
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
import { join, resolve } from "node:path";
import { createInterface } from "node:readline";
import { Client } from "@modelcontextprotocol/sdk/client/index.js";
import { StreamableHTTPClientTransport } from "@modelcontextprotocol/sdk/client/streamableHttp.js";
import { getServiceLassoMcpCapabilities } from "../../../dist/runtime/operator/mcp.js";

const bin = resolve(process.argv[2]),
  key = () => randomBytes(32).toString("hex");
const root = await mkdtemp(join(tmpdir(), "guarded-"));
const work = join(root, "work"),
  catalog = join(root, "services");
const admin = key(),
  reader = key(),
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
const privateInputs = [admin, reader, operator, config, observer];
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
    const [line] = await once(
      createInterface({ input: child.stdout }),
      "line",
      { signal: AbortSignal.timeout(10000) },
    );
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
    ]);
    const maint = await connect(config, [...inspect, "configure_service"]);
    const read = await connect(reader);
    await run({ op, maint, read, url });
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
async function plan(call, action, ttl = 30) {
  const data = await call(action, { serviceId, confirmationTtlSeconds: ttl });
  assert.equal(data.status, "preflight");
  assert.equal(data.confirmation.status, "pending");
  assert.equal(data.safety.mutating, false);
  assert.deepEqual(data.preflight.targets, ["demo"]);
  const args = {
    execute: true,
    serviceId,
    confirmationId: data.confirmation.id,
    confirmationPhrase: data.confirmation.confirmationPhrase,
    idempotencyKey: key(),
  };
  privateInputs.push(args.confirmationPhrase, args.idempotencyKey);
  return args;
}
let start, first, id;
try {
  await mkdir(work, { mode: 0o700 });
  await mkdir(join(catalog, serviceId), { recursive: true });
  await writeFile(
    join(catalog, serviceId, "service.json"),
    JSON.stringify({
      id: serviceId,
      name: "Demo",
      executable: join(bin, "lasso-process-fixture"),
      args: ["sleep"],
    }),
  );
  await session(async ({ op, maint, read, url }) => {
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
  await session(async ({ op, read }) => {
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
