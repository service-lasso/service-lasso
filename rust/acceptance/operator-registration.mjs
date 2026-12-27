// Public registration HTTP. Only the transport for the named service.json is replaced.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { randomBytes, createHash } from "node:crypto";
import {
  mkdir,
  writeFile,
  mkdtemp,
  readFile,
  rm,
  readdir,
} from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, isAbsolute } from "node:path";
import { fixture } from "./http-fixtures.mjs";
const [bin, probe, pin] = process.argv.slice(2);
assert.ok(isAbsolute(bin));
const root = await mkdtemp(join(tmpdir(), "register-native-")),
  work = join(root, "work"),
  catalog = join(root, "catalog"),
  source = join(root, "source");
const key = () => randomBytes(32).toString("hex"),
  admin = key(),
  observer = key();
const hash = (data) => createHash("sha256").update(data).digest("hex");
const manifest = await readFile(
  new URL("../api/examples/registration-fixture.json", import.meta.url),
);
const target = join(catalog, "added", "service.json");
const input = {
  repo: "service-lasso/lasso-node",
  tag: "v1.0.0",
  expectedCommit: "b".repeat(40),
  expectedManifestSha256: hash(manifest),
};
const env = {
  PATH: "",
  ...Object.fromEntries(
    ["SystemRoot", "WINDIR"]
      .filter((k) => process.env[k])
      .map((k) => [k, process.env[k]]),
  ),
};
let owner, origin;
let passed = false;
async function start() {
  owner = fixture(
    join(bin, "examples/registration-fixture"),
    [
      work,
      catalog,
      join(bin, "lasso-process-custodian"),
      join(bin, "lasso-api"),
    ],
    {
      ...env,
      LASSO_WRITABLE_CATALOG: "1",
      SERVICE_LASSO_API_TOKEN: admin,
      LASSO_OBSERVER_TOKEN: observer,
    },
  );
  origin = await owner.ready;
}
async function stop() {
  assert.equal(await owner.close(), true);
  owner = null;
}
async function call(path, data, status = 200, identity = admin) {
  const r = await fetch(origin + "/api/operator/v2/" + path, {
    method: data ? "POST" : "GET",
    headers: {
      "content-type": "application/json",
      "x-service-lasso-admin-token": identity,
    },
    body: JSON.stringify(data),
    signal: AbortSignal.timeout(5000),
  });
  const text = await r.text();
  for (const secret of [admin, observer, root])
    assert.ok(!text.includes(secret));
  assert.equal(r.status, status, path + " " + text.slice(0, 128));
  return JSON.parse(text).data;
}
try {
  await mkdir(work, { mode: 0o700 });
  await mkdir(join(source, "demo"), { recursive: true });
  await writeFile(
    join(source, "demo/service.json"),
    JSON.stringify({
      id: "demo",
      name: "Demo",
      executable: join(bin, "lasso-process-fixture"),
      args: ["sleep"],
    }),
  );
  await writeFile(join(root, "REGISTRATION-HTTP-FIXTURE"), "fixture-v1\n");
  const prepared = spawnSync(
    join(bin, "lasso-gateway"),
    ["--prepare-editor", source, catalog, work],
    { env, timeout: 10000, encoding: "utf8" },
  );
  assert.equal(prepared.status, 0, prepared.stderr);
  await start();
  const avail = "register/availability",
    preview = "register/preview",
    execute = "register/execute";
  const grant = await call(avail);
  assert.equal(grant.availability.available, true);
  assert.equal(
    (await call(avail, undefined, 200, observer)).availability.reasonCode,
    "permission_denied",
  );
  const body = { ...input, expectedRevision: grant.expectedRevision };
  await call(preview, body, 403, observer);
  await call(preview, { ...body, repo: "service-lasso/not-approved" }, 403);
  await call(preview, { ...body, expectedRevision: "stale" }, 409);
  await call(preview, { ...body, expectedCommit: "x" }, 400);
  await call(preview, { ...body, url: "https://example.invalid" }, 400);
  await call(preview, { ...body, expectedManifestSha256: "d".repeat(64) }, 503);
  let op, retry;
  if (probe) {
    assert.ok(isAbsolute(probe));
    assert.equal(hash(await readFile(probe)), pin);
    const result = spawnSync(probe, ["registration"], {
      env: {
        ...env,
        REGISTRATION_TEST_ORIGIN: origin,
        REGISTRATION_TEST_ADMIN_TOKEN: admin,
        REGISTRATION_TEST_OBSERVER_TOKEN: observer,
        REGISTRATION_TEST_REPO: input.repo,
        REGISTRATION_TEST_TAG: input.tag,
        REGISTRATION_TEST_EXPECTED_COMMIT: input.expectedCommit,
        REGISTRATION_TEST_EXPECTED_MANIFEST_SHA256:
          input.expectedManifestSha256,
      },
      timeout: 60000,
      encoding: "utf8",
    });
    for (const secret of [admin, observer, root])
      assert.ok(!(result.stdout + result.stderr).includes(secret));
    assert.equal(result.status, 0, result.stderr + result.stdout);
    const proof = JSON.parse(result.stdout);
    assert.equal(proof.registration, true);
    assert.equal(proof.registeredRowVerified, true);
    assert.equal(proof.sameRootRead, true);
    assert.equal(proof.observerRefused, true);
    assert.equal(proof.runtimeInstallationImplied, false);
    assert.equal(proof.repositoryIndependentlyReadBack, false);
    op = proof.receipt.operationId;
  } else {
    const p = await call(preview, body);
    assert.deepEqual(p.selection, { ...input, targetServiceId: "added" });
    retry = {
      planId: p.planId,
      expectedRevision: p.expectedRevision,
      idempotencyKey: key(),
      confirmationId: p.confirmation.id,
      confirmationResponse: p.confirmation.phraseKey,
    };
    await call(execute, { ...retry, confirmationResponse: "wrong" }, 409);
    await call(execute, { ...retry, expectedRevision: "stale" }, 409);
    await call(execute, retry, 403, observer);
    assert.deepEqual(await readdir(source), ["demo"]);
    const result = await call(execute, retry);
    assert.equal(result.kind, "accepted");
    assert.equal(result.operation.status, "succeeded");
    op = result.operation.operationId;
    assert.equal((await call(execute, retry)).operation.operationId, op);
    await call(execute, { ...retry, planId: "wrong" }, 409);
  }
  assert.match(op, /^sro_[a-f0-9]{32}$/);
  await stop();
  await start();
  if (retry)
    assert.equal((await call(execute, retry)).operation.operationId, op);
  const { operation } = await call("operations/" + op);
  assert.equal(operation.actionId, "service_registration");
  assert.equal(operation.status, "succeeded");
  assert.equal(operation.serviceId, "added");
  assert.equal(
    (await call("installed")).rows.find((s) => s.serviceId === "added")
      .installed,
    false,
  );
  assert.deepEqual(await readFile(target), manifest);
  assert.deepEqual(await readdir(join(catalog, "added")), ["service.json"]);
  assert.deepEqual(await readdir(source), ["demo"]);
  console.log(
    JSON.stringify({
      ok: true,
      transport: "fixed fixture",
      actualRustClient: Boolean(probe),
      registration: true,
      runtimeInstalled: false,
      restart: true,
    }),
  );
  passed = true;
} finally {
  if (owner) await stop();
  if (passed) await rm(root, { recursive: true });
  else console.error("Retained failed fixture", root);
}
