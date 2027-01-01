// External SDK driver. The native gateway, policy and service have no product runtime on PATH.
import { Client, evidence } from "./evidence.mjs";
import { StdioClientTransport } from "@modelcontextprotocol/sdk/client/stdio.js";
import assert from "node:assert/strict";
import {
  mkdir,
  mkdtemp,
  readFile,
  readdir,
  access,
  rm,
  writeFile,
} from "node:fs/promises";
import { spawn, spawnSync, execFileSync } from "node:child_process";
import { createHash, randomBytes } from "node:crypto";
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
    await assert.rejects(access(join(work, ".service-lasso", "native-instance.json")), {code:"ENOENT"});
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
await writeFile(join(root, "UPDATE-HTTP-FIXTURE"), "generated-update-http-v1\n");
execFileSync(join(bin, "examples/update-http-fixture"), [work], {stdio:"inherit"});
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
  { SERVICE_LASSO_MCP_MODE: "\u0085guarded" },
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
  for (const descriptor of contract.tools) {
    const name = descriptor.name.slice("service_lasso_".length);
    if (["operation_status", "list_operations", "logs_summary"].includes(name))
      continue;
    const args = descriptor.inputSchema.required?.includes("serviceId")
      ? { serviceId: "demo" }
      : {};
    const reply = await tool(client, name, args);
    assert.ok(!reply.isError, name);
    assert.ok(reply.structuredContent?.contractVersion, name);
  }
  for (const name of [
    "start_service",
    "restart_service",
    "stop_service",
    "install_service",
  ]) {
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
    if (name === "start_service") {
      const logs = await tool(client, "logs_summary", { serviceId });
      assert.ok(!logs.isError, "running log summary");
      assert.ok(logs.structuredContent?.contractVersion);
    }
    if (name === "install_service")
      assert.equal(change.result.resultingState[0].installed, true);
    else
      assert.equal(
        change.result.resultingState[0].running,
        name !== "stop_service",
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
    5,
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
async function confirmed(client, name, fields = {}) {
  const preview = (await tool(client, name, fields)).structuredContent;
  assert.equal(preview?.status, "preflight", name);
  const args = {
    ...fields,
    execute: true,
    confirmationId: preview.confirmation.id,
    confirmationPhrase: preview.confirmation.confirmationPhrase,
    idempotencyKey: key(),
  };
  if (name === "download_update") return terminal(client, name, args);
  const data = (await tool(client, name, args)).structuredContent;
  assert.ok(data, name);
  return data;
}
async function terminal(client, name, args) {
  const accepted = (await tool(client, name, args)).structuredContent;
  assert.equal(accepted.operation.status, "queued");
  for (let i = 0; i < 100; i++) {
    await wait(100);
    const { operation } = (
      await tool(client, "operation_status", {
        operationId: accepted.operation.operationId,
      })
    ).structuredContent;
    if (operation.status === "queued") continue;
    assert.equal(operation.status, "succeeded");
    assert.equal(operation.cancellationSupported, false);
    assert.deepEqual(
      (await tool(client, name, args)).structuredContent.operation,
      operation,
    );
    return;
  }
  assert.fail("No terminal update result");
}
await session(enabled, async (client) => {
  const pinned = { serviceId: "pinned" };
  await terminal(client, "check_updates", {
    ...pinned,
    execute: true,
    idempotencyKey: key(),
  });
  await confirmed(client, "download_update", pinned);
  assert.equal(
    (await confirmed(client, "install_update", {...pinned, force: true})).status,
    "succeeded",
  );
  assert.equal(
    (await tool(client, "update_status", pinned)).structuredContent.services[0]
      .state,
    "installed",
  );
  for (const [name, fields] of [
    ["configure_service", { serviceId: "demo" }],
    ["set_autostart", { autostart: true }],
    ["start_all"],
    ["reload_runtime"],
    ["stop_all"],
    ["set_autostart", { autostart: false }],
  ]) {
    const change = await confirmed(client, name, fields);
    assert.equal(change.status, "succeeded", name);
    if (["start_all", "stop_all"].includes(name))
      assert.equal(
        change.result.resultingState[0].running,
        name === "start_all",
      );
  }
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

let setupInvoke, setupResult;
await session(enabled, async (client) => {
  const preview = (await tool(client, "run_setup_step", step)).structuredContent;
  assert.equal(preview.status, "preflight");
  setupInvoke = {
    ...step,
    execute: true,
    confirmationId: preview.confirmation.id,
    confirmationPhrase: preview.confirmation.confirmationPhrase,
    idempotencyKey: key(),
  };
  setupResult = (await tool(client, "run_setup_step", setupInvoke)).structuredContent;
  assert.equal(setupResult.status, "succeeded");
  assert.equal(setupResult.idempotency.replayed, false);
});
// session() verifies owner exit and locator removal before starting a new gateway.
await session(enabled, async (client) => {
  const replay = (await tool(client, "run_setup_step", setupInvoke)).structuredContent;
  assert.equal(replay.status, "replayed");
  assert.equal(replay.idempotency.replayed, true);
  assert.deepEqual(replay.result, setupResult.result);
  const changed = await tool(client, "run_setup_step", { ...setupInvoke, stepId: "prepare" });
  assert.equal(changed.isError, true);
});
const outputs = (
  await readdir(work, { recursive: true, withFileTypes: true })
).filter((f) => f.name === "effects");
assert.equal(outputs.length, 1);
assert.equal(
  await readFile(join(outputs[0].parentPath, "effects"), "utf8"),
  "x",
);
const observed = evidence();
assert.deepEqual(observed.tools, names(all));
assert.deepEqual(
  observed.resources,
  contract.resources.map((r) => r.uri).sort(),
);
assert.deepEqual(
  observed.templates,
  contract.templates.map((r) => r.uriTemplate).sort(),
);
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
await assert.rejects(access(join(work, ".service-lasso", "native-instance.json")), {code:"ENOENT"});
clean(eof.stdout + eof.stderr);
const replies = eof.stdout
  .trim()
  .split("\n")
  .map((s) => JSON.parse(s));
assert.equal(replies.length, 3);
assert.equal(replies[0].error.code, -32700);
assert.equal(replies[1].error.code, -32700);
assert.deepEqual(replies[2], { jsonrpc: "2.0", id: 3, result: {} });
// Transport failure has the existing close semantics. Retirement still requires
// a confirmed Runtime stop; it does not attest that input was valid.
const truncated = spawnSync(command, args, {cwd:root, env, input:'{"jsonrpc":"2.0"', encoding:"utf8", timeout:10000});
assert.equal(truncated.status, 0);
assert.equal(truncated.stdout, "");
await assert.rejects(access(join(work, ".service-lasso", "native-instance.json")), {code:"ENOENT"});
const brokenOutput = spawn(command, args, {cwd:root, env, stdio:["pipe","pipe","pipe"]});
brokenOutput.stdout.destroy();
brokenOutput.stdin.on("error", () => {});
brokenOutput.stdin.end('{"jsonrpc":"2.0","id":1,"method":"ping"}\n');
const brokenExit = await new Promise((resolve, reject) => {
  const deadline = setTimeout(() => reject(new Error("owned broken-output shutdown timed out")), 10000);
  brokenOutput.once("error", e => {clearTimeout(deadline); reject(e);});
  brokenOutput.once("close", (code, signal) => {clearTimeout(deadline); resolve({code,signal});});
});
assert.deepEqual(brokenExit, {code:0,signal:null});
await assert.rejects(access(join(work, ".service-lasso", "native-instance.json")), {code:"ENOENT"});
if (process.platform === "linux") {
  const crashRoot = await mkdtemp(join(tmpdir(), "stdio-native-crash-"));
  const crashWork = join(crashRoot, "workspace");
  const crashCatalog = join(crashRoot, "catalog");
  await mkdir(crashCatalog);
  await writeFile(join(crashRoot, "UPDATE-HTTP-FIXTURE"), "generated-update-http-v1\n");
  execFileSync(join(bin, "examples/update-http-fixture"), [crashWork]);
  const crashArgs = [crashWork, crashCatalog, args[2], args[3]];
  const transport = new StdioClientTransport({command, args:crashArgs, cwd:crashRoot, env, stderr:"pipe"});
  const client = new Client({name:"native-stdio-crash-proof", version:"1.0.0"});
  client.onerror = () => {};
  await client.connect(transport, {timeout:10000});
  await client.listTools();
  const pid = transport.pid;
  const children = new Set();
  for (const tid of await readdir(`/proc/${pid}/task`)) {
    try { for (const child of (await readFile(`/proc/${pid}/task/${tid}/children`, "utf8")).trim().split(/\s+/).filter(Boolean)) children.add(child); } catch (e) { if(e.code !== "ENOENT") throw e; }
  }
  assert.ok(children.size > 0);
  const locator = join(crashWork, ".service-lasso", "native-instance.json");
  const saved = await readFile(locator);
  process.kill(pid, "SIGKILL");
  await client.close();
  const alive = async child => {
    try { return !(await readFile(`/proc/${child}/stat`, "utf8")).split(") ")[1].startsWith("Z "); }
    catch(e) { if(["ENOENT", "ESRCH"].includes(e.code)) return false; throw e; }
  };
  for(let i=0; i<100 && (await Promise.all([...children].map(alive))).some(Boolean); i++) await wait(50);
  assert.ok(!(await Promise.all([...children].map(alive))).some(Boolean), "owned policy descendant must exit");
  assert.deepEqual(await readFile(locator), saved);
  const retry = spawnSync(command, crashArgs, {cwd:crashRoot, env, input:"", encoding:"utf8", timeout:10000});
  assert.equal(retry.status, 1);
  assert.match(retry.stderr, /legacy state requires migration/);
  assert.deepEqual(await readFile(locator), saved, "unclean owner evidence must remain unchanged");
  // Only this generated fixture is removed, after owned descendants are gone
  // and the required refusal plus stable evidence bytes have been observed.
  await rm(crashRoot, {force:true, recursive:true});
}
await rm(root, { force: true, recursive: true });
console.log(
  JSON.stringify({
    transport: "stdio",
    ...(process.argv[3] === "--installed-observations"
      ? { observed: { tools: observed.tools, resources: observed.resources, templates: observed.templates } }
      : {}),
    tools: observed.tools.length,
    resources: observed.resources.length,
    templates: observed.templates.length,
    ok: true,
  }),
);
