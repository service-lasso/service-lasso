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
import { Client } from "@modelcontextprotocol/sdk/client/index.js";
import { StreamableHTTPClientTransport } from "@modelcontextprotocol/sdk/client/streamableHttp.js";
import { buildMcpConfigDriftPayload } from "../../../dist/runtime/operator/mcp.js";
import {
  getLifecycleState,
  setLifecycleState,
} from "../../../dist/runtime/lifecycle/store.js";
import { createServiceRegistry } from "../../../dist/runtime/manager/DependencyGraph.js";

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
const manifest = {
  id: "demo",
  name: "Demo",
  executable: join(bin, "lasso-process-fixture"),
  args: ["sleep"],
  install: { files: [{ path: "install.ini", content: secret }] },
  config: { files },
};
const discovered = [{ manifest, serviceRoot: reference }];
const context = { discovered, registry: createServiceRegistry(discovered) };
const name = "service_lasso_config_drift",
  uri = "servicelasso://services/demo/drift";
const client = new Client({ name: "drift", version: "1.0.0" });
let proc, exit;
try {
  await mkdir(work, { mode: 0o700 });
  await mkdir(join(reference, "runtime"), { recursive: true });
  await mkdir(join(catalog, "demo"), { recursive: true });
  await writeFile(join(catalog, "demo/service.json"), JSON.stringify(manifest));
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
  "PASS native MCP drift tool and resource match reference before and after config, edit and deletion, refuse redirects and wrong roles",
);
