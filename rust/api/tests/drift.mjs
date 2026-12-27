// Compare the unmodified reference projector with the real native SDK transport.
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { randomBytes } from "node:crypto";
import { once } from "node:events";
import {
  mkdir,
  mkdtemp,
  readdir,
  rm,
  symlink,
  writeFile,
} from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { createInterface } from "node:readline";
import { Client } from "./evidence.mjs";
import { StreamableHTTPClientTransport } from "@modelcontextprotocol/sdk/client/streamableHttp.js";
import {
  buildMcpRuntimeStatusPayload,
  buildMcpConfigDriftPayload,
  buildMcpUpdatesPayload,
  buildMcpRecoveryPayload,
  buildMcpRoutesPayload,
  buildMcpSecretMetadataPayload,
  buildMcpDiagnosticsSummaryPayload,
} from "../../../dist/runtime/operator/mcp.js";
import {
  getLifecycleState,
  setLifecycleState,
} from "../../../dist/runtime/lifecycle/store.js";
import {
  createServiceRegistry,
  DependencyGraph,
} from "../../../dist/runtime/manager/DependencyGraph.js";

const bin = resolve(process.argv[2]);
const root = await mkdtemp(join(tmpdir(), "native-drift-"));
const work = join(root, "work"),
  catalog = join(root, "catalog"),
  reference = join(root, "reference");
const random = () => randomBytes(32).toString("hex");
const admin = random(),
  reader = random(),
  audit = random(),
  secret = random();
const files = [
  { path: "runtime/z.ini", content: secret },
  { path: "runtime/a.ini", content: "test" },
];
const network = {
  id: "network",
  name: "Network",
  broker: {
    imports: [
      { ref: "fixture.credential", required: false },
      { ref: "other.test" },
    ],
    accessPolicy: {
      grants: [{ namespace: "fixture", operations: ["resolve"] }],
    },
    writeback: {
      allowedOperations: ["rotate"],
      allowedRefs: ["fixture.credential"],
    },
  },
  env: {
    TEST: "${fixture.credential}",
    UNKNOWN: "${missing.test}",
    LOCAL: "${MY_TOKEN}",
    PLAIN: secret,
  },
  ports: { web: 40121, tcp: 40122 },
  endpoints: [
    {
      id: "web",
      kind: "network",
      protocol: "https",
      exposure: "lan",
      port: { default: 443 },
    },
    { id: "negotiated", kind: "network", port: { strategy: "automatic" } },
    { id: "unavailable", kind: "network" },
    {
      id: "localApi",
      kind: "network",
      protocol: "http",
      port: { default: 8023 },
    },
    {
      id: "nonHttp",
      kind: "network",
      exposure: "public",
      port: { default: 8102 },
    },
    { id: "pipe", kind: "ipc" },
  ],
  portmapping: { webAlias: "${WEB_PORT}", customPort: "8811" },
  urls: [
    {
      label: "web",
      url:
        "https://user:" +
        secret +
        "@example.invalid:43150/admin/api?q=" +
        secret +
        "#" +
        secret,
    },
    { label: "web", url: "https://example.invalid/?access_token=" + secret },
    { label: "not a URL", url: "invalid" },
  ],
  executable: join(bin, "lasso-process-fixture"),
};
const manifest = {
  id: "demo",
  name: "Demo",
  executable: join(bin, "lasso-process-fixture"),
  args: ["sleep"],
  install: { files: [{ path: "install.ini", content: secret }] },
  config: { files },
};
const discovered = [
  { manifest, serviceRoot: reference },
  { manifest: network, serviceRoot: join(reference, "network") },
];
const registry = createServiceRegistry(discovered);
const context = {
  version: process.argv[3]?.startsWith("--installed-version=")
    ? process.argv[3].slice("--installed-version=".length)
    : "0.1.0",
  discovered,
  registry,
  graph: new DependencyGraph(registry),
  sharedGlobalEnv: {},
};
const name = "service_lasso_config_drift",
  uri = "servicelasso://services/demo/drift";
const client = new Client({ name: "drift", version: "1.0.0" });
let proc, exit;
try {
  await mkdir(work, { mode: 0o700 });
  await mkdir(join(reference, "runtime"), { recursive: true });
  await mkdir(join(catalog, "demo"), { recursive: true });
  await writeFile(join(catalog, "demo/service.json"), JSON.stringify(manifest));
  await mkdir(join(catalog, "network"));
  await writeFile(
    join(catalog, "network/service.json"),
    JSON.stringify(network),
  );
  proc = spawn(
    join(bin, "lasso-gateway"),
    [
      work,
      catalog,
      join(bin, "lasso-process-custodian"),
      join(bin, "lasso-api"),
    ],
    {
      cwd: root,
      env: {
        PATH: "",
        SERVICE_LASSO_API_TOKEN: admin,
        LASSO_OBSERVER_TOKEN: random(),
        LASSO_MCP_READ_TOKEN: reader,
        LASSO_MCP_AUDIT_TOKEN: audit,
      },
      stdio: ["pipe", "pipe", "inherit"],
    },
  );
  exit = once(proc, "exit");
  const [line] = await once(createInterface({ input: proc.stdout }), "line", {
    signal: AbortSignal.timeout(10000),
  });
  const url = new URL("/api/mcp", JSON.parse(line).api);
  assert.equal(url.hostname, "127.0.0.1");
  await client.connect(
    new StreamableHTTPClientTransport(url, {
      requestInit: { headers: { authorization: "Bearer " + reader } },
    }),
  );
  const runtime = "service_lasso_runtime_status";
  const expectedStatus = await buildMcpRuntimeStatusPayload({
    ...context,
    workspaceRoot: reference,
  });
  const status = await client.callTool({ name: runtime, arguments: {} });
  const resource = await client.readResource({ uri: "servicelasso://runtime" });
  for (const actual of [
    status.structuredContent,
    JSON.parse(resource.contents[0].text),
  ]) {
    assert.deepEqual(
      { ...actual, generatedAt: expectedStatus.generatedAt },
      expectedStatus,
    );
  }
  assert.equal(
    (await client.callTool({ name: runtime, arguments: { serviceId: "demo" } }))
      .isError,
    true,
  );
  for (const [name, uri, referenceProject] of [
    [
      "service_lasso_secret_metadata",
      "servicelasso://secret-metadata",
      buildMcpSecretMetadataPayload,
    ],
    [
      "service_lasso_diagnostics_summary",
      "servicelasso://diagnostics",
      buildMcpDiagnosticsSummaryPayload,
    ],
  ]) {
    for (const serviceId of [undefined, "network", "demo"]) {
      const expected = await referenceProject(context, serviceId);
      const reply = await client.callTool({
        name,
        arguments: serviceId ? { serviceId } : {},
      });
      assert.ok(!reply.isError);
      const compare = (actual) => {
        assert.ok(!JSON.stringify(actual).includes(secret));
        assert.deepEqual(
          { ...actual, generatedAt: expected.generatedAt },
          expected,
        );
      };
      compare(reply.structuredContent);
      if (!serviceId)
        compare(
          JSON.parse((await client.readResource({ uri })).contents[0].text),
        );
    }
  }
  const history = (name, args) =>
    client.callTool({ name: "service_lasso_" + name, arguments: args });
  const updates = "update_status",
    recovery = "recovery_status";
  for (const id of ["demo", "network"])
    setLifecycleState(id, { ...getLifecycleState(id), installed: true });
  const stable = (payload) =>
    JSON.parse(
      JSON.stringify(payload, (k, v) => {
        if (["generatedAt", "updatedAt"].includes(k)) {
          assert.ok(Number.isFinite(Date.parse(v)));
          return "timestamp";
        }
        return v;
      }),
    );
  for (const args of [
    { limit: 1 },
    { cursor: "1" },
    { serviceId: "demo" },
    { serviceId: "network" },
  ]) {
    const expected = await buildMcpUpdatesPayload(context, args);
    const actual = await history(updates, args);
    assert.deepEqual(stable(actual.structuredContent), stable(expected));
    if (args.serviceId) {
      const read = await client.readResource({
        uri: "servicelasso://services/" + args.serviceId + "/updates",
      });
      assert.deepEqual(
        stable(JSON.parse(read.contents[0].text)),
        stable(expected),
      );
    }
  }
  const baseline = await buildMcpRecoveryPayload(context, "demo");
  const recover = async (args) =>
    (await history(recovery, { serviceId: "demo", ...args })).structuredContent;
  assert.deepEqual(stable(await recover({})), stable(baseline));
  const readRecovery = async () =>
    JSON.parse(
      (
        await client.readResource({
          uri: "servicelasso://services/demo/recovery",
        })
      ).contents[0].text,
    );
  assert.deepEqual(stable(await readRecovery()), stable(baseline));
  for (const tool of [updates, recovery]) {
    for (const args of [
      { limit: 0 },
      { limit: 101 },
      { cursor: "03" },
      { cursor: "9" },
      { serviceId: "absent" },
      { path: "elsewhere" },
    ])
      assert.equal(
        (await history(tool, { serviceId: "demo", ...args })).isError,
        true,
      );
  }
  const routeTool = "service_lasso_list_routes";
  for (const serviceId of [undefined, "network", "demo"]) {
    const routes = JSON.parse(
      JSON.stringify(await buildMcpRoutesPayload(context, serviceId)),
    );
    const sameRoutes = (response) => {
      assert.ok(!JSON.stringify(response).includes(secret));
      assert.deepEqual(
        { ...response, generatedAt: routes.generatedAt },
        routes,
      );
    };
    const response = await client.callTool({
      name: routeTool,
      arguments: serviceId ? { serviceId } : {},
    });
    assert.ok(!response.isError);
    sameRoutes(response.structuredContent);
    const uri = serviceId
      ? "servicelasso://services/" + serviceId + "/routes"
      : "servicelasso://routes";
    const read = await client.readResource({ uri });
    sameRoutes(JSON.parse(read.contents[0].text));
  }
  for (const args of [
    { serviceId: "missing" },
    { url: "https://example.invalid" },
  ]) {
    assert.equal(
      (await client.callTool({ name: routeTool, arguments: args })).isError,
      true,
    );
  }
  const call = (args) => client.callTool({ name, arguments: args });
  function normalize(payload) {
    for (const value of [
      secret,
      admin,
      reader,
      root,
      bin,
      "z.ini",
      "a.ini",
      "install.ini",
    ])
      assert.ok(!JSON.stringify(payload).includes(value));
    const { generatedAt, checkedAt, ...data } = payload;
    assert.ok(
      Number.isFinite(Date.parse(generatedAt)) &&
        Number.isFinite(Date.parse(checkedAt)),
    );
    return data;
  }
  async function compare() {
    const expected = normalize(
      await buildMcpConfigDriftPayload(context, "demo"),
    );
    const tool = await call({ serviceId: "demo" });
    assert.ok(!tool.isError);
    assert.deepEqual(normalize(tool.structuredContent), expected);
    const resource = await client.readResource({ uri });
    assert.equal(resource.contents[0].uri, uri);
    assert.deepEqual(
      normalize(JSON.parse(resource.contents[0].text)),
      expected,
    );
  }
  for (const args of [
    {},
    { serviceId: "absent" },
    { serviceId: "demo", path: "runtime/z.ini" },
  ]) {
    assert.equal((await call(args)).isError, true);
  }
  const denied = await fetch(url, {
    method: "POST",
    headers: {
      authorization: "Bearer " + audit,
      "content-type": "application/json",
    },
    body: JSON.stringify({
      jsonrpc: "2.0",
      id: 1,
      method: "tools/call",
      params: { name, arguments: { serviceId: "demo" } },
    }),
  });
  assert.equal((await denied.json()).result.isError, true);
  await compare();
  const response = await fetch(new URL("/api/services/demo/config", url), {
    method: "POST",
    headers: {
      authorization: "Bearer " + admin,
      "content-type": "application/json",
    },
    body: '{"confirm":true}',
  });
  assert.equal(response.status, 200);
  const generations = join(
    work,
    ".service-lasso/native-state/services/run/demo",
  );
  const names = await readdir(generations);
  assert.equal(names.length, 1);
  const native = join(generations, names[0]);
  for (const file of files)
    await writeFile(join(reference, file.path), file.content);
  setLifecycleState("demo", { ...getLifecycleState("demo"), configured: true });
  await compare();
  async function action(verb, key, status) {
    const response = await fetch(new URL("/api/services/demo/" + verb, url), {
      method: "POST",
      headers: {
        authorization: "Bearer " + admin,
        "content-type": "application/json",
        "idempotency-key": key,
      },
      body: JSON.stringify({ confirm: true }),
    });
    assert.equal(response.status, status);
  }
  await action("restart", "rejected", 409);
  await action("start", "start", 200);
  await action("restart", "once", 200);
  await action("restart", "once", 200);
  await action("stop", "stop", 200);
  const first = await recover({ limit: 1 });
  assert.deepEqual(first.pagination, { total: 2, limit: 1, nextCursor: "1" });
  assert.equal(first.events[0].ok, true);
  assert.equal((await recover({ cursor: "1" })).events[0].ok, false);
  assert.deepEqual(
    (await readRecovery()).events.map((e) => e.kind),
    ["restart", "restart"],
  );
  for (const base of [native, reference]) {
    await writeFile(join(base, files[0].path), "operator edit");
    await rm(join(base, files[1].path));
  }
  await compare();
  await symlink(join(reference, files[0].path), join(native, files[1].path));
  assert.equal((await call({ serviceId: "demo" })).isError, true);
  await assert.rejects(client.readResource({ uri }));
} finally {
  try {
    await client.close();
  } finally {
    if (proc) {
      proc.stdin.end();
      const timer = setTimeout(() => proc.kill("SIGKILL"), 10000);
      try {
        assert.equal((await exit)[0], 0);
      } finally {
        clearTimeout(timer);
      }
    }
    await rm(root, { recursive: true, force: true });
  }
}
console.log(
  "PASS native MCP diagnostics, declaration metadata, routes, drift tool and resource match reference before and after config, edit and deletion, refuse redirects and wrong roles",
);
