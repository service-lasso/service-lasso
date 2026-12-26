// External SDK driver. The native gateway, policy and service have no product runtime on PATH.
import { Client } from "@modelcontextprotocol/sdk/client/index.js";
import { StdioClientTransport } from "@modelcontextprotocol/sdk/client/stdio.js";
import assert from "node:assert/strict";
import {
  mkdir,
  mkdtemp,
  readFile,
  readdir,
  rm,
  writeFile,
} from "node:fs/promises";
import { spawnSync } from "node:child_process";
import { randomBytes } from "node:crypto";
import { join, resolve } from "node:path";
import { tmpdir } from "node:os";
import { setTimeout as wait } from "node:timers/promises";
import "./contracts.mjs";
import { catalogFixture } from "./catalog-fixture.mjs";

const bin = resolve(process.argv[2]),
  root = await mkdtemp(join(tmpdir(), "stdio-native-"));
const work = join(root, "workspace"),
  catalog = join(root, "catalog");
const key = () => randomBytes(32).toString("hex");
const env = {
  PATH: "",
  SERVICE_LASSO_API_TOKEN: key(),
  LASSO_OBSERVER_TOKEN: key(),
  SERVICE_LASSO_MCP_STDIO: "1",
  SERVICE_LASSO_MCP_STDIO_CREDENTIAL: key(),
  SERVICE_LASSO_MCP_STDIO_ACTOR: "fixture-actor",
  SERVICE_LASSO_MCP_STDIO_CLIENT_ID: "fixture-client",
};
const command = join(bin, "lasso-gateway"),
  args = [
    work,
    catalog,
    join(bin, "lasso-process-custodian"),
    join(bin, "lasso-api"),
  ];
const read = async (name) =>
  JSON.parse(
    await readFile(new URL("../src/" + name + ".json", import.meta.url)),
  );
const contract = await read("mcp-contracts"),
  guarded = await read("mcp-guarded");
const all = [...contract.tools, ...guarded];
const scopes = [
  "read",
  "logs:read",
  "audit:read",
  "lifecycle:write",
  "config:write",
  "update:write",
  "runtime:admin",
]
  .map((s) => "service-lasso:" + s)
  .join(",");
const names = (tools) => tools.map((t) => t.name).sort();
const clean = (out) => {
  for (const k of [
    env.SERVICE_LASSO_MCP_STDIO_CREDENTIAL,
    env.SERVICE_LASSO_API_TOKEN,
    env.LASSO_OBSERVER_TOKEN,
    root,
  ])
    assert.ok(!JSON.stringify(out).includes(k), "private data exposed");
};
async function session(extra, test) {
  const transport = new StdioClientTransport({
    command,
    args,
    cwd: root,
    env: { ...env, ...extra },
    stderr: "pipe",
  });
  const errors = [];
  transport.stderr.on("data", (chunk) => errors.push(chunk));
  const client = new Client({ name: "native-stdio-proof", version: "1.0.0" });
  const faults = [];
  client.onerror = () => faults.push("protocol error");
  let pid;
  try {
    await client.connect(transport, { timeout: 10000 });
    pid = transport.pid;
    assert.ok(pid > 0);
    await test(client, pid);
  } finally {
    await client.close();
    if (pid) assert.throws(() => process.kill(pid, 0), { code: "ESRCH" });
    clean(Buffer.concat(errors).toString());
    assert.deepEqual(faults, []);
  }
}
const tool = async (client, name, args = {}) => {
  const response = await client.callTool({
    name: "service_lasso_" + name,
    arguments: args,
  });
  clean(response);
  return response;
};
await mkdir(work, { mode: 0o700 });
await mkdir(join(catalog, "demo"), { recursive: true });
await writeFile(
  join(catalog, "demo", "service.json"),
  JSON.stringify({
    id: "demo",
    name: "Demo",
    executable: join(bin, "lasso-process-fixture"),
    args: ["sleep"],
  }),
);
for (const bad of [
  { SERVICE_LASSO_MCP_STDIO_CREDENTIAL: env.SERVICE_LASSO_API_TOKEN },
  { LASSO_MCP_READ_TOKEN: env.SERVICE_LASSO_MCP_STDIO_CREDENTIAL },
  { SERVICE_LASSO_MCP_MODE: "disabled" },
  { SERVICE_LASSO_MCP_MODE: "invalid" },
  { SERVICE_LASSO_MCP_STDIO_CREDENTIAL: "" },
  { SERVICE_LASSO_MCP_STDIO_ACTOR: "bad actor" },
  { SERVICE_LASSO_MCP_STDIO_CLIENT_ID: "" },
  { SERVICE_LASSO_MCP_STDIO_SCOPES: "service-lasso:read,bad" },
  { SERVICE_LASSO_MCP_STDIO_SCOPES: "service-lasso:runtime:admin" },
]) {
  const proc = spawnSync(command, args, {
    cwd: root,
    env: { ...env, ...bad },
    timeout: 10000,
  });
  assert.equal(proc.status, 1);
  assert.equal(proc.stdout.length, 0);
  clean(proc.stderr.toString());
}
await session({}, async (client) => {
  const tools = (await client.listTools()).tools;
  assert.equal(tools.length, 12);
  assert.ok(names(tools).includes("service_lasso_logs_summary"));
  assert.ok(!names(tools).includes("service_lasso_start_service"));
  const denied = await tool(client, "start_service", { serviceId: "demo" });
  assert.equal(denied.isError, true);
  const services = await tool(client, "list_services");
  assert.ok(services.structuredContent);
  clean(services);
});
await session({ SERVICE_LASSO_MCP_STDIO_SCOPES: scopes }, async (client) => {
  assert.ok(
    !names((await client.listTools()).tools).includes(
      "service_lasso_start_service",
    ),
  );
  assert.equal(
    (await tool(client, "start_service", { serviceId: "demo" })).isError,
    true,
  );
});
const enabled = {
  SERVICE_LASSO_MCP_MODE: "guarded",
  SERVICE_LASSO_MCP_STDIO_SCOPES: scopes,
};
await catalogFixture(work, catalog);
let operationId;
await session(enabled, async (client, pid) => {
  const tools = (await client.listTools()).tools;
  assert.deepEqual(names(tools), names(all));
  for (const t of tools) {
    const ref = all.find((e) => e.name === t.name);
    for (const field of [
      "inputSchema",
      "outputSchema",
      "annotations",
      "title",
      "description",
    ])
      assert.deepEqual(t[field], ref[field]);
  }
  const resources = (await client.listResources()).resources;
  const templates = (await client.listResourceTemplates()).resourceTemplates;
  assert.deepEqual(
    resources.map((r) => r.uri).sort(),
    contract.resources.map((r) => r.uri).sort(),
  );
  assert.deepEqual(
    templates.map((r) => r.uriTemplate).sort(),
    contract.templates.map((r) => r.uriTemplate).sort(),
  );
  for (const uri of [
    ...resources.map((r) => r.uri),
    ...templates.map((r) => r.uriTemplate.replace("{serviceId}", "demo")),
  ]) {
    const result = await client.readResource({ uri });
    assert.equal(result.contents[0].uri, uri);
    assert.ok(JSON.parse(result.contents[0].text).contractVersion);
    clean(result);
  }
  if (process.platform === "linux") {
    const children = async () => [
      ...new Set(
        (
          await Promise.all(
            (await readdir("/proc/" + pid + "/task")).map(async (tid) => {
              try {
                return (
                  await readFile(
                    "/proc/" + pid + "/task/" + tid + "/children",
                    "utf8",
                  )
                )
                  .trim()
                  .split(/\s+/)
                  .filter(Boolean);
              } catch {
                return [];
              }
            }),
          )
        ).flat(),
      ),
    ];
    const before = await children();
    assert.equal(before.length, 1);
    process.kill(Number(before[0]), "SIGKILL");
    for (
      let i = 0;
      i < 100 && !(await children()).some((p) => p !== before[0]);
      i++
    )
      await wait(50);
    assert.ok((await children()).some((p) => p !== before[0]));
    await client.ping();
  }
  for (const name of ["start_service", "stop_service", "install_service"]) {
    const serviceId = name === "install_service" ? "pinned" : "demo";
    const preview = (await tool(client, name, { serviceId })).structuredContent;
    assert.equal(preview.status, "preflight");
    const args = {
      serviceId,
      execute: true,
      confirmationId: preview.confirmation.id,
      confirmationPhrase: preview.confirmation.confirmationPhrase,
      idempotencyKey: key(),
    };
    const change = (await tool(client, name, args)).structuredContent;
    assert.equal(change.status, "succeeded");
    if (name === "install_service")
      assert.equal(change.result.resultingState[0].installed, true);
    else
      assert.equal(
        change.result.resultingState[0].running,
        name === "start_service",
      );
    assert.equal(
      (await tool(client, name, args)).structuredContent.idempotency.replayed,
      true,
    );
  }

  const check = { serviceId: "pinned", execute: true, idempotencyKey: key() };
  const queued = (await tool(client, "check_updates", check)).structuredContent;
  assert.equal(queued.operation.status, "queued");
  operationId = queued.operation.operationId;
  const cancelled = (await tool(client, "cancel_operation", { operationId }))
    .structuredContent;
  assert.equal(cancelled.operation.status, "cancelled");
  assert.deepEqual(cancelled.cancellation, {
    result: "requested",
    terminal: true,
  });
  assert.deepEqual(
    (await tool(client, "check_updates", check)).structuredContent.operation,
    cancelled.operation,
  );
  assert.equal(
    (await tool(client, "list_operations")).structuredContent.pagination.total,
    4,
  );
});
await session(
  {
    ...enabled,
    SERVICE_LASSO_MCP_STDIO_SCOPES: scopes.split(",").reverse().join(" "),
  },
  async (client) => {
    assert.equal(
      (await tool(client, "operation_status", { operationId }))
        .structuredContent.operation.status,
      "cancelled",
    );
  },
);
for (const change of [
  { SERVICE_LASSO_MCP_STDIO_ACTOR: "different" },
  { SERVICE_LASSO_MCP_STDIO_CLIENT_ID: "other" },
  { SERVICE_LASSO_MCP_STDIO_CREDENTIAL: key() },
  {
    SERVICE_LASSO_MCP_STDIO_SCOPES:
      "service-lasso:read service-lasso:update:write",
  },
]) {
  await session({ ...enabled, ...change }, async (client) => {
    assert.equal(
      (await tool(client, "operation_status", { operationId })).isError,
      true,
    );
    assert.equal(
      (await tool(client, "list_operations")).structuredContent.pagination
        .total,
      0,
    );
  });
}
// Verify clean EOF exit explicitly: the SDK itself can forcibly terminate a stuck owner.
const frames =
  [
    "{",
    '{"jsonrpc":"2.0","method":"ping","id":1,"id":2}',
    '{"jsonrpc":"2.0","method":"notifications/initialized"}',
    '{"jsonrpc":"2.0","id":3,"method":"ping"}',
  ].join("\n") + "\n";
const eof = spawnSync(command, args, {
  cwd: root,
  env,
  input: frames,
  timeout: 10000,
  encoding: "utf8",
});
assert.equal(eof.status, 0);
clean(eof.stdout + eof.stderr);
const replies = eof.stdout
  .trim()
  .split("\n")
  .map((s) => JSON.parse(s));
assert.equal(replies.length, 3);
assert.equal(replies[0].error.code, -32700);
assert.equal(replies[1].error.code, -32700);
assert.deepEqual(replies[2], { jsonrpc: "2.0", id: 3, result: {} });
await rm(root, { force: true, recursive: true });
console.log(
  JSON.stringify({
    transport: "stdio",
    tools: all.length,
    resources: contract.resources.length,
    templates: contract.templates.length,
    ok: true,
  }),
);
