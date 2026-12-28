// Generated writable editor. No Node or Go in the native process PATH.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { randomBytes } from "node:crypto";
import { mkdir, mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, isAbsolute } from "node:path";
import { fixture } from "./http-fixtures.mjs";
const bin = process.argv[2];
assert.ok(bin && isAbsolute(bin), "ABSOLUTE_BIN_DIR required");
const root = await mkdtemp(join(tmpdir(), "lasso-meta-"));
const admin = randomBytes(32).toString("hex"),
  observer = randomBytes(32).toString("hex");
let child,
  api,
  done = false;
const base = "/api/operator/v2/services/demo/";
async function call(path, status, body, token = admin) {
  const response = await fetch(api + path, {
    method: body ? "PATCH" : "GET",
    headers: {
      ...(token ? { authorization: "Bearer " + token } : {}),
      ...(body ? { "content-type": "application/json" } : {}),
    },
    body: body && JSON.stringify(body),
    signal: AbortSignal.timeout(10000),
  });
  if (response.ok && path.startsWith("/api/operator/"))
    assert.equal(response.headers.get("cache-control"), "no-store");
  const text = await response.text();
  assert.ok(
    ![root, admin, observer, "private-note"].some((s) => text.includes(s)),
  );
  assert.equal(response.status, status, path);
  return JSON.parse(text).data ?? JSON.parse(text);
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
  await mkdir(join(source, "other"));
  await writeFile(
    join(source, "other/service.json"),
    JSON.stringify({ ...manifest, id: "other", name: "Other" }),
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
  const { readServiceMetaRevision, compareAndSwapServiceMeta } =
    await import("../../dist/runtime/state/meta.js");
  const ref = join(root, "reference");
  await mkdir(ref, { mode: 0o700 });
  const path = base + "meta",
    discovery = "/api/operator/v2/discovery";
  const caps = async (suffix, token) =>
    (await call(discovery + suffix, 200, undefined, token)).capabilities.find(
      (c) => c.id === "service_meta_patch",
    );
  assert.equal(await caps(""), undefined);
  assert.equal(
    (await caps("?metadata=cas&mutations=cas&plans=queue")).availability
      .available,
    true,
  );
  assert.equal(
    (await caps("?metadata=cas", observer)).availability.available,
    false,
  );
  await call(path, 401, undefined, null);
  await call(path + "?bad=1", 400);
  await call(base.replace("demo", "missing") + "meta", 404);
  const original = await call(path, 200);
  assert.deepEqual(await call(path, 200, undefined, observer), original);
  const expectedRevision = original.sourceRevision;
  const other = path.replace("demo", "other");
  const independent = await call(other, 200);
  assert.notEqual(independent.sourceRevision, expectedRevision);
  await call(other, 409, { expectedRevision, favorite: true });
  await call(path, 403, { expectedRevision, favorite: true }, observer);
  for (const body of [
    {},
    { expectedRevision },
    { favorite: true },
    { expectedRevision, favorite: 1 },
    { expectedRevision, favorite: true, extra: true },
    ...[
      { x: 0 },
      { x: 100001, y: 0 },
      { x: 0, y: -100001 },
      { x: 1.1, y: 1 },
      { x: 1, y: 2, z: 3 },
      false,
      [],
    ].map((position) => ({ expectedRevision, position })),
  ]) {
    await call(path, 400, body);
  }
  let current = original,
    reference = await readServiceMetaRevision(ref);
  for (const edit of [
    { favorite: false },
    { favorite: true, position: { x: -100000, y: 100000 } },
    { position: { x: 4, y: -7 } },
    { position: null },
    { favorite: false },
  ]) {
    const next = await call(path, 200, {
      expectedRevision: current.sourceRevision,
      ...edit,
    });
    const compared = await compareAndSwapServiceMeta(ref, reference.revision, {
      favorite: edit.favorite,
      dependencyGraphPosition: edit.position,
    });
    assert.equal(
      next.sourceRevision === current.sourceRevision,
      compared.revision === reference.revision,
    );
    assert.match(next.sourceRevision, /^meta-[a-f0-9]{64}$/);
    assert.deepEqual(next, {
      serviceId: "demo",
      sourceRevision: next.sourceRevision,
      favorite: compared.meta.favorite,
      position: compared.meta.dependencyGraphPosition,
      availability: { supported: true, available: true, reasonCode: null },
    });
    assert.deepEqual(await call(path, 200), next);
    current = next;
    reference = compared;
  }
  await call(path, 409, { expectedRevision, favorite: true });
  await child.close();
  child = null;
  await start();
  assert.deepEqual(await call(path, 200), current);
  const direct = "/api/services/demo/meta";
  await call(direct, 200, { favorite: true });
  await call(direct, 200, { favorite: false });
  for (let i = 0; i < 130; i++)
    await call("/api/services/other/meta", 200, { favorite: i % 2 === 0 });
  await call(path, 409, {
    expectedRevision: current.sourceRevision,
    favorite: true,
  });
  await call(other, 409, {
    expectedRevision: independent.sourceRevision,
    favorite: true,
  });
  await call(direct, 200, { dependencyGraphPosition: { x: 4.5, y: 2 } });
  await call(path, 503);
  await call(direct, 200, { dependencyGraphPosition: null });
  assert.equal((await call(path, 200)).position, null);
  await child.close();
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
    reference: 5,
    reopen: true,
    directABA: true,
    legacyRefusal: true,
  }),
);
