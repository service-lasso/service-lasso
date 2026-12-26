import { ZipArchive } from "../../tests/helpers/zip-fixture.mjs";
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
const root = await mkdtemp(join(tmpdir(), "catalog-native-")),
  work = join(root, "work"),
  catalog = join(root, "catalog"),
  source = join(root, "source");
const key = () => randomBytes(32).toString("hex"),
  admin = key(),
  observer = key();
const hash = (data) => createHash("sha256").update(data).digest("hex");
const archive = (version) => {
  const zip = new ZipArchive();
  zip.addFile(
    "package/service.json",
    Buffer.from(
      JSON.stringify({
        id: "catalog-service",
        name: "Catalog service",
        description: "Fixture",
        version,
        healthcheck: { type: "process" },
      }),
    ),
  );
  zip.addFile("package/data.txt", Buffer.from(version));
  return zip.toBuffer();
};
const bytes = archive("v1"),
  file = join(root, "fixture.zip");
const target = join(catalog, "catalog-service");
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
    join(bin, "examples/catalog-fixture"),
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
  for (const secret of [admin, observer, root, "PRIVATE_CANARY"])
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
  await writeFile(join(root, "CATALOG-HTTP-FIXTURE"), "fixture-v1\n");
  const prepared = spawnSync(
    join(bin, "lasso-gateway"),
    ["--prepare-editor", source, catalog, work],
    { env, timeout: 10000, encoding: "utf8" },
  );
  assert.equal(prepared.status, 0, prepared.stderr);
  await writeFile(file, bytes);
  await start();
  const pkg = "different-package",
    base = "catalog/" + pkg + "/install/",
    avail = base + "availability",
    preview = base + "preview",
    execute = base + "execute";
  const page = await call("catalog?limit=1");
  assert.equal(page.rows[0].installed, false);
  assert.equal(
    (await call("catalog?cursor=" + encodeURIComponent(page.nextCursor)))
      .rows[0].packageId,
    "second",
  );
  await call(
    "catalog?cursor=" + encodeURIComponent(page.nextCursor),
    undefined,
    409,
    observer,
  );
  await call(avail, undefined, 403, observer);
  const grant = await call(avail);
  assert.equal(grant.availability.available, true);
  assert.equal(grant.selection.sha256, hash(bytes));
  const body = { expectedRevision: grant.expectedRevision };
  await call(preview, { ...body, url: "https://example.invalid" }, 400);
  await call(preview, { expectedRevision: "stale" }, 409);
  await writeFile(file, archive("v2"));
  await call(preview, body, 409);
  await writeFile(file, bytes);
  let op, retry;
  if (probe) {
    assert.ok(isAbsolute(probe));
    assert.equal(hash(await readFile(probe)), pin);
    const result = spawnSync(probe, ["catalog-install"], {
      env: {
        ...env,
        CATALOG_TEST_ORIGIN: origin,
        CATALOG_TEST_PACKAGE: pkg,
        CATALOG_TEST_ADMIN_TOKEN: admin,
        CATALOG_TEST_OBSERVER_TOKEN: observer,
      },
      timeout: 60000,
      encoding: "utf8",
    });
    for (const secret of [admin, observer, root, "PRIVATE_CANARY"])
      assert.ok(!(result.stdout + result.stderr).includes(secret));
    assert.equal(result.status, 0, result.stderr + result.stdout);
    const proof = JSON.parse(result.stdout);
    assert.equal(proof.catalogInstall, true);
    assert.equal(proof.catalogProjectionVerified, true);
    assert.equal(proof.sameRootRead, true);
    assert.equal(proof.observerRefused, true);
    op = proof.receipt.operationId;
  } else {
    const p = await call(preview, body);
    assert.deepEqual(p.selection, grant.selection);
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
    await writeFile(file, archive("v2"));
    await call(execute, retry, 409);
    await writeFile(file, bytes);
    const result = await call(execute, retry);
    assert.equal(result.kind, "accepted");
    assert.equal(result.operation.status, "succeeded");
    op = result.operation.operationId;
    assert.equal((await call(execute, retry)).operation.operationId, op);
    await call(execute, { ...retry, planId: "wrong" }, 409);
  }
  assert.match(op, /^mcp-operation-[a-f0-9]{32}$/);
  await stop();
  await start();
  if (retry)
    assert.equal((await call(execute, retry)).operation.operationId, op);
  const { operation } = await call("operations/" + op);
  assert.equal(operation.actionId, "service_install");
  assert.equal(operation.status, "succeeded");
  assert.equal(operation.serviceId, "catalog-service");
  const row = (await call("catalog")).rows[0];
  assert.equal(row.serviceId, "catalog-service");
  assert.equal(row.installed, true);
  assert.equal(row.installedVersion, "v1");
  assert.equal(await readFile(join(target, "data.txt"), "utf8"), "v1");
  assert.equal(
    JSON.parse(await readFile(join(target, "service.json"), "utf8")).version,
    "v1",
  );
  assert.deepEqual((await readdir(target)).sort(), [
    "data.txt",
    "service.json",
  ]);
  const local = (await call("installed")).rows.find(
    (s) => s.serviceId === "catalog-service",
  );
  assert.equal(local.installed, true); // The fixture has no external artifact.
  assert.equal(local.running, false);
  assert.equal(local.installedVersion, null);
  console.log(
    JSON.stringify({
      catalog: true,
      actualRustClient: Boolean(probe),
      restart: true,
      transport: "fixed ZIP",
      externalArtifact: false,
      running: false,
    }),
  );
  passed = true;
} finally {
  if (owner) await stop();
  if (passed) await rm(root, { recursive: true });
  else console.error("Retained failed fixture", root);
}
