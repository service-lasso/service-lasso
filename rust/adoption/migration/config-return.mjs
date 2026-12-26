// Copy-only Linux rehearsal, using private roots and actual versioned HTTP clients.
import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import { randomBytes, createHash } from "node:crypto";
import { mkdir, mkdtemp, writeFile, readFile, rm } from "node:fs/promises";
import { once } from "node:events";
import { tmpdir } from "node:os";
import { isAbsolute, join } from "node:path";
import { fileURLToPath } from "node:url";
import { fixture } from "../../acceptance/http-fixtures.mjs";

const bin = process.argv[2];
assert.ok(process.platform === "linux" && isAbsolute(bin));
const root = await mkdtemp(join(tmpdir(), "lasso-migration-"));
const path = (name) => join(root, name);
const tool = (name) => join(bin, "lasso-" + name);
const admin = randomBytes(32).toString("hex");
const env = {
  PATH: "",
  HOME: root,
  SERVICE_LASSO_API_TOKEN: admin,
  LASSO_OBSERVER_TOKEN: randomBytes(32).toString("hex"),
  LASSO_WRITABLE_CATALOG: "1",
};
const config = "/api/services/demo/config";
const file = (dir) => path(dir + "/demo/service.json");
const current = path("native/.service-lasso/native-state/state.json");
const digest = (bytes) => createHash("sha256").update(bytes).digest("hex");
const exportBin = tool("migration-rehearsal");
let owner,
  api,
  complete = false,
  accepted,
  legacyStaleRejected;
async function close() {
  assert.ok(await owner.close());
  owner = null;
}
async function reference(dir) {
  const workspace = path(dir + "-work");
  await mkdir(workspace, { mode: 0o700 });
  owner = fixture(
    process.execPath,
    [
      fileURLToPath(
        new URL("../../acceptance/http-reference.mjs", import.meta.url),
      ),
      workspace,
      path(dir),
    ],
    {
      PATH: "",
      HOME: root,
      SERVICE_LASSO_WORKSPACE_ROOT: workspace,
      SERVICE_LASSO_LOCAL_ADMIN_TOKEN: admin,
    },
  );
  api = await owner.ready;
}
async function call(endpoint, status, body, key) {
  const response = await fetch(api + endpoint, {
    method: body ? (endpoint === config ? "PUT" : "POST") : "GET",
    headers: {
      authorization: "Bearer " + admin,
      "content-type": "application/json",
      ...(key ? { "idempotency-key": key } : {}),
    },
    body: body && JSON.stringify(body),
    signal: AbortSignal.timeout(10000),
  });
  assert.equal(
    response.status,
    status,
    endpoint + " returned " + response.status,
  );
  return response.json();
}
function transfer(reason, hash = accepted) {
  const run = spawnSync(exportBin, [root, "config-return", hash], {
    env,
    timeout: 12000,
    encoding: "utf8",
  });
  assert.equal(run.status, reason ? 1 : 0, run.stderr.slice(0, 150));
  if (reason) assert.match(run.stderr, reason);
  else
    assert.deepEqual(JSON.parse(run.stdout), {
      exported: true,
      launchAuthorized: false,
    });
}
async function interrupt() {
  const child = spawn(
    exportBin,
    [root, "config-return", accepted, "ConfigStaged"],
    { env, stdio: ["ignore", "pipe", "inherit"] },
  );
  const exit = once(child, "exit");
  try {
    const [line] = await once(child.stdout, "data", {
      signal: AbortSignal.timeout(10000),
    });
    assert.equal(String(line).trim(), "PAUSED ConfigStaged");
    transfer(/lease is already held/);
  } finally {
    child.kill("SIGKILL");
    assert.equal((await exit)[1], "SIGKILL");
  }
}
try {
  for (const dir of ["source/demo", "native", "previous/demo"])
    await mkdir(path(dir), { recursive: true, mode: 0o700 });
  await writeFile(path("REHEARSAL"), "generated-only-v1\n", { mode: 0o600 });
  const manifest = {
    id: "demo",
    name: "Before",
    description: "Configuration return fixture",
    executable: tool("process-fixture"),
    args: ["sleep"],
  };
  const original = JSON.stringify(manifest, null, 2);
  await writeFile(file("source"), original, { mode: 0o600 });
  await reference("source");
  const prior = await call(config, 200);
  assert.equal(prior.content, original);
  await close();
  const init = spawnSync(
    tool("gateway"),
    ["--prepare-editor", path("source"), path("catalog"), path("native")],
    { env, timeout: 15000 },
  );
  assert.equal(init.status, 0, init.stderr.toString().slice(0, 150));
  owner = fixture(
    tool("gateway"),
    [path("native"), path("catalog"), tool("process-custodian"), tool("api")],
    env,
  );
  api = await owner.ready;
  const draft = await call(config, 200);
  assert.equal(draft.hash, prior.hash);
  assert.equal(draft.content, original);
  const content = JSON.stringify({ ...manifest, name: "Accepted" }, null, 2);
  const request = {
    content,
    expectedRevision: draft.revision,
    expectedHash: draft.hash,
  };
  const saved = await call(config, 200, request, "accepted-edit");
  accepted = saved.hash;
  await call(config, 409, { ...request, content: original }, "stale-edit");
  assert.equal((await call(config, 200)).hash, accepted);
  const bytes = await readFile(file("catalog"));
  assert.equal(digest(bytes), accepted);
  await call("/api/services/demo/start", 200, { confirm: true });
  transfer(/lease is already held/);
  await call("/api/services/demo/stop", 200, { confirm: true });
  await close();
  const snapshot = await readFile(current);
  transfer(/catalog edit drift/, prior.hash);
  await writeFile(file("source"), original + " ");
  transfer(/source or backup changed/);
  await writeFile(file("source"), original);
  await interrupt();
  const stage = path("previous/demo/service.pending");
  assert.deepEqual(await readFile(stage), bytes);
  await writeFile(stage, original);
  transfer(/divergent stage/);
  await writeFile(stage, bytes);
  transfer();
  transfer(/existing output/);
  assert.deepEqual(await readFile(file("previous")), bytes);
  // An unconditional writer must never receive the accepted return copy
  // for this negative trial. Keep the original and native catalogs intact.
  await mkdir(path("sacrificial/demo"), { recursive: true, mode: 0o700 });
  await writeFile(file("sacrificial"), bytes, { mode: 0o600 });
  await reference("sacrificial");
  const staleResponse = await fetch(api + config, {
    method: "PUT",
    headers: {
      authorization: "Bearer " + admin,
      "content-type": "application/json",
    },
    body: JSON.stringify({ ...request, content: original }),
    signal: AbortSignal.timeout(10000),
  });
  assert.ok([200, 409].includes(staleResponse.status));
  await staleResponse.arrayBuffer();
  legacyStaleRejected = staleResponse.status === 409;
  assert.equal(
    (await call(config, 200)).hash === accepted,
    legacyStaleRejected,
  );
  await close();
  await reference("previous");
  const imported = await call(config, 200);
  assert.equal(imported.hash, accepted);
  assert.equal(imported.content, bytes.toString());
  const edit = {
    ...request,
    content: JSON.stringify({ ...manifest, name: "Returned" }),
  };

  assert.equal((await call(config, 200)).hash, accepted);
  const next = await call(config, 200, {
    ...edit,
    expectedHash: accepted,
    expectedRevision: imported.revision,
  });
  assert.notEqual(next.hash, accepted);
  assert.equal((await call(config, 200)).hash, next.hash);
  await close();
  assert.deepEqual(await readFile(current), snapshot);
  assert.deepEqual(await readFile(file("catalog")), bytes);
  assert.equal(await readFile(file("source"), "utf8"), original);
  complete = true;
} finally {
  if (owner) await close();
  if (complete) await rm(root, { recursive: true });
  else console.error("Retained generated configuration trial", root);
}
console.log(
  JSON.stringify({
    ok: true,
    configuration: true,
    stopped: true,
    priorRead: true,
    interrupted: true,
    lease: true,
    nativeStaleRejected: true,
    legacyStaleRejected,
    writeHandoffAuthorized: false,
    priorWrite: true,
    liveAdoption: false,
  }),
);
