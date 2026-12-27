// Generated writable editor. No Node or Go in the native process PATH.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { randomBytes } from "node:crypto";
import {
  mkdir,
  mkdtemp,
  readdir,
  readFile,
  rm,
  writeFile,
} from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, isAbsolute } from "node:path";
import { fixture } from "./http-fixtures.mjs";
const bin = process.argv[2];
assert.ok(bin && isAbsolute(bin), "ABSOLUTE_BIN_DIR required");
const root = await mkdtemp(join(tmpdir(), "lasso-removal-"));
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
  if (response.ok)
    assert.equal(response.headers.get("cache-control"), "no-store");
  const text = await response.text();
  assert.ok(
    ![root, admin, observer, "private-note"].some((s) => text.includes(s)),
  );
  assert.equal(response.status, status, path);
  return JSON.parse(text).data;
}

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
    config: { files: [{ path: "runtime/demo.ini", content: "private-note" }] },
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
  const { buildOperatorV2RemovalForm } =
    await import("../../dist/server/operator-v2-forms.js");
  const file = join(catalog, "demo/service.json"),
    before = await readFile(file);
  const formPath = base + "removal-form",
    execute = base + "execute",
    preview = base + "preview";
  await call(formPath, 401, undefined, null);
  const denied = await call(formPath, 200, undefined, observer);
  assert.deepEqual(
    denied,
    buildOperatorV2RemovalForm(
      { manifest },
      denied.definitionRevision,
      denied.generation,
      null,
      { supported: true, available: false, reasonCode: "permission_denied" },
    ),
  );
  // A successful login commits an audit generation. Issue the peer session before the tested grant.
  const auth = await fetch(api + "/api/runtime/auth/local", {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ method: "token", token: admin }),
  });
  assert.equal(auth.status, 200);
  const other = (await auth.json()).session.token;
  assert.ok(other && other !== admin);
  const form = await call(formPath, 200);
  assert.equal(form.availability.available, true);
  assert.match(form.expectedRevision, /^service-removal-[a-f0-9]{64}$/);
  assert.deepEqual(
    form,
    buildOperatorV2RemovalForm(
      { manifest },
      form.definitionRevision,
      form.generation,
      form.expectedRevision,
      { supported: true, available: true, reasonCode: null },
    ),
  );
  const actionId = "service_remove_retain_data";
  const request = {
    actionId,
    definitionRevision: form.definitionRevision,
    expectedRevision: form.expectedRevision,
    input: { retainData: true },
  };
  for (const input of [
    { retainData: false },
    { retainData: true, purge: true },
    {},
    null,
  ])
    await call(preview, 400, { ...request, input });
  await call(preview, 409, { ...request, expectedRevision: "stale" });
  await call(preview, 409, { ...request, definitionRevision: "stale" });
  await call(preview, 403, request, observer);
  const p = await call(preview, 200, request);
  assert.deepEqual(p.targets, ["demo"]);
  assert.deepEqual(p.effects, [
    "detach_registration",
    "remove_eligible_artifact",
    "retain_data",
    "retain_recovery",
  ]);
  const generic = {
    planId: p.planId,
    expectedRevision: p.expectedRevision,
    idempotencyKey: "once",
    confirmationId: p.confirmation.id,
    confirmationResponse: p.confirmation.phraseKey,
  };
  const proof = { ...generic, actionId, confirm: true };
  await call(execute, 409, generic);
  await call(execute, 400, { ...proof, confirm: false });
  await call(execute, 400, { ...proof, purge: true });
  await call(execute, 409, { ...proof, confirmationResponse: "wrong" });
  await call(execute, 409, proof, other);
  assert.deepEqual(await readFile(file), before);
  const accepted = await call(execute, 200, proof);
  assert.equal(accepted.operation.status, "succeeded");
  assert.equal(accepted.operation.actionId, actionId);
  const op = "/api/operator/v2/operations/" + accepted.operation.operationId;
  await call(op, 404, undefined, other);
  await call(execute, 409, proof, other);
  async function verify() {
    assert.deepEqual((await call(op, 200)).operation, accepted.operation);
    assert.deepEqual(await call(execute, 200, proof), accepted);
    await call(execute, 409, { ...proof, confirmationResponse: "wrong" });
    await call(formPath, 404);
    assert.deepEqual((await call("/api/operator/v2/services", 200)).rows, []);
    const vault = join(catalog, ".service-lasso-removed"),
      slots = await readdir(vault);
    assert.equal(slots.length, 1);
    assert.deepEqual(
      await readFile(join(vault, slots[0], "service/service.json")),
      before,
    );
    assert.deepEqual(
      JSON.parse(await readFile(join(source, "demo/service.json"))),
      manifest,
    );
    assert.ok(!(await readdir(catalog)).includes("demo"));
  }
  await verify();
  assert.equal(await child.close(), true);
  await start();
  await verify();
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
    retained: true,
    replay: true,
    restart: true,
    qualified: false,
  }),
);
