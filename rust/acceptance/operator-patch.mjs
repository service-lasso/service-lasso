// Generated writable editor. No Node or Go in the native process PATH.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { randomBytes } from "node:crypto";
import { mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, isAbsolute } from "node:path";
import { fixture } from "./http-fixtures.mjs";
const bin = process.argv[2];
assert.ok(bin && isAbsolute(bin), "ABSOLUTE_BIN_DIR required");
const root = await mkdtemp(join(tmpdir(), "lasso-config-"));
const admin = randomBytes(32).toString("hex"),
  observer = randomBytes(32).toString("hex");
let child,
  api,
  done = false;
const base = "/api/operator/v2/services/demo/";
async function call(path, status, body, token = admin) {
  const response = await fetch(api + path, {
    method: body ? "POST" : "GET",
    headers: {
      ...(token ? { authorization: "Bearer " + token } : {}),
      ...(body ? { "content-type": "application/json" } : {}),
    },
    body: body && JSON.stringify(body),
    signal: AbortSignal.timeout(10000),
  });
  if (response.ok) assert.equal(response.headers.get("cache-control"), "no-store");
  const text = await response.text();
  assert.ok(
    ![root, admin, observer, "private-note"].some((s) => text.includes(s)),
  );
  assert.equal(response.status, status, path);
  return JSON.parse(text).data;
}
const form = () => call(base + "config-form", 200);
try {
  const source = join(root, "source"),
    catalog = join(root, "catalog"),
    workspace = join(root, "work");
  for (const name of ["source", "work", "home"])
    await mkdir(join(root, name), { mode: 0o700 });
  await mkdir(join(source, "demo"));
  const manifest = {
    id: "demo",
    name: "Before",
    description: "Configuration fixture",
    executable: join(bin, "lasso-process-fixture"),
    args: ["sleep"],
  };
  await writeFile(
    join(source, "demo/service.json"),
    JSON.stringify(manifest, null, 2),
  );
  const env = {
    ...Object.fromEntries(
      ["SystemRoot", "WINDIR"]
        .filter((k) => process.env[k])
        .map((k) => [k, process.env[k]]),
    ),
    PATH: "",
    HOME: join(root, "home"),
    USERPROFILE: join(root, "home"),
  };
  const gateway = join(bin, "lasso-gateway"),
    args = [
      workspace,
      catalog,
      join(bin, "lasso-process-custodian"),
      join(bin, "lasso-api"),
    ];
  const identity = {
    ...env,
    SERVICE_LASSO_API_TOKEN: admin,
    LASSO_OBSERVER_TOKEN: observer,
  };
  const prepared = spawnSync(
    gateway,
    ["--prepare-editor", source, catalog, workspace],
    { env, encoding: "utf8", timeout: 10000 },
  );
  assert.equal(prepared.status, 0);
  assert.deepEqual(JSON.parse(prepared.stdout), { prepared: true });
  async function start() {
    child = fixture(gateway, args, {
      ...identity,
      LASSO_WRITABLE_CATALOG: "1",
    });
    api = await child.ready;
  }
  await start();
  const original = await form();
  assert.equal(original.fields.length, 18);
  assert.deepEqual(original.catalogs, []);
  const field = (form, key) => form.fields.find((x) => x.selector === key);
  assert.equal(field(original, "monitoring.enabled").readonly, false);
  assert.equal(field(original, "updates.track").readonly, true);
  const preview = base + "config-preview",
    execute = base + "execute";
  const input = {
    expectedRevision: original.definitionRevision,
    operations: [{ op: "set", selector: "monitoring.enabled", value: true }],
  };
  await call(preview, 401, input, null);
  await call(preview, 403, input, observer);
  await call(preview, 409, { ...input, expectedRevision: "stale" });
  await call(preview, 400, {
    ...input,
    operations: [...input.operations, ...input.operations],
  });
  await call(preview, 400, {
    ...input,
    operations: [{ op: "set", selector: "env", value: "private-note" }],
  });
  await call(preview, 403, {
    ...input,
    operations: [
      { op: "set", selector: "updates.track", value: "private-note" },
    ],
  });
  await call(preview, 422, {
    ...input,
    operations: [{ op: "unset", selector: "monitoring.enabled" }],
  });
  const auth = await fetch(api + "/api/runtime/auth/local", {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ method: "token", token: admin }),
  });
  assert.equal(auth.status, 200);
  const other = (await auth.json()).session.token;
  assert.ok(other && other !== admin);
  const plan = await call(preview, 200, input);
  assert.equal(plan.actionId, "config_patch");
  assert.equal(plan.modelEpoch, original.modelEpoch);
  assert.equal(plan.expectedRevision, original.definitionRevision);
  assert.deepEqual(plan.effects, ["materialize_config"]);
  const disk = async () =>
    JSON.parse(await readFile(join(catalog, "demo", "service.json"), "utf8"));
  assert.deepEqual(await disk(), manifest);
  const proof = {
    planId: plan.planId,
    confirmationId: plan.confirmation.id,
    confirmationResponse: plan.confirmation.phraseKey,
    expectedRevision: plan.expectedRevision,
    idempotencyKey: "patch-once",
  };
  await call(execute, 409, proof, other);
  await call(execute, 409, { ...proof, confirmationResponse: "wrong" });
  await call(execute, 400, { ...proof, operations: input.operations });
  assert.deepEqual(await disk(), manifest);
  const accepted = await call(execute, 200, proof);
  assert.equal(accepted.operation.status, "succeeded");
  assert.equal(accepted.operation.actionId, "config_patch");
  assert.deepEqual(await disk(), {
    ...manifest,
    monitoring: { enabled: true },
  });
  const read = "/api/operator/v2/operations/" + accepted.operation.operationId;
  await call(read, 404, undefined, other);
  await call(execute, 409, proof, other);
  assert.deepEqual((await call(read, 200)).operation, accepted.operation);
  assert.deepEqual(await call(execute, 200, proof), accepted);
  await call(execute, 409, { ...proof, idempotencyKey: "other" });
  await call(preview, 409, input);
  const after = await form();
  assert.notEqual(after.definitionRevision, original.definitionRevision);
  assert.equal(field(after, "monitoring.enabled").value, true);
  assert.equal(await child.close(), true);
  child = null;
  await start();
  assert.deepEqual(await call(execute, 200, proof), accepted);
  assert.equal(field(await form(), "monitoring.enabled").value, true);
  const next = await call(preview, 200, {
    expectedRevision: after.definitionRevision,
    operations: [{ op: "unset", selector: "monitoring.enabled" }],
  });
  const removed = await call(execute, 200, {
    planId: next.planId,
    confirmationId: next.confirmation.id,
    confirmationResponse: next.confirmation.phraseKey,
    expectedRevision: next.expectedRevision,
    idempotencyKey: "patch-twice",
  });
  assert.equal(removed.operation.status, "succeeded");
  assert.equal(field(await form(), "monitoring.enabled").value, null);
  assert.deepEqual((await disk()).monitoring, {});
  assert.equal(await child.close(), true);
  child = null;
  done = true;
} finally {
  if (child) await child.close();
  if (done) await rm(root, { force: true, recursive: true });
  else console.error("retained generated workspace", root);
}
console.log(
  JSON.stringify({
    ok: true,
    scalar: true,
    denials: true,
    restart: true,
    readback: true,
    qualified: false,
  }),
);
