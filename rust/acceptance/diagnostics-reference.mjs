// #2550. Independent owners and workspaces, shared public manifest inputs.
import { spawnSync } from "node:child_process";
import assert from "node:assert/strict";
import { randomBytes } from "node:crypto";
import { mkdir, mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, isAbsolute } from "node:path";
import { fixture } from "./http-fixtures.mjs";
const bin = process.argv[2];
assert.ok(isAbsolute(bin));
const root = await mkdtemp(join(tmpdir(), "lasso-paired-"));
const token = () => randomBytes(32).toString("hex");
const admin = token(),
  observer = token(),
  canary = token(),
  children = [];
async function launch(native, unsafe = false) {
  const base = join(root, unsafe ? "unsafe" : native ? "native" : "reference"),
    home = join(base, "home"),
    work = join(base, "work"),
    catalog = join(base, "catalog");
  for (const path of [base, home, catalog]) await mkdir(path, { mode: 0o700 });
  for (const [id, depend_on] of Object.entries({
    base: [],
    demo: ["base"],
    peer: ["base"],
    client: ["demo"],
  })) {
    await mkdir(join(catalog, id));
    await writeFile(
      join(catalog, id, "service.json"),
      JSON.stringify({
        id,
        name: id,
        description: "Example " + id,
        version: "1",
        depend_on,
        executable: join(bin, "lasso-process-fixture"),
        args: ["sleep"],
        ports: id === "base" ? { DEMO_PORT: 8123 } : {},
        env: { DEMO_PASSWORD: canary },
        ...(unsafe
          ? {
              description: work,
              version: "Bearer " + canary,
              role: { raw: canary },
              ports: { BAD: canary, OUT_OF_RANGE: 65536, OK: 8123 },
            }
          : {}),
      }),
    );
  }
  const env = {
    PATH: "",
    HOME: home,
    USERPROFILE: home,
    SERVICE_LASSO_WORKSPACE_ROOT: work,
  };
  if (native) {
    await writeFile(
      join(base, "UPDATE-HTTP-FIXTURE"),
      "generated-update-http-v1\n",
    );
    assert.equal(
      spawnSync(join(bin, "examples", "update-http-fixture"), [work], {
        env,
        timeout: 10000,
      }).status,
      0,
    );
  } else await mkdir(work, { mode: 0o700 });
  const owner = native
    ? fixture(
        join(bin, "lasso-gateway"),
        [
          work,
          catalog,
          join(bin, "lasso-process-custodian"),
          join(bin, "lasso-api"),
        ],
        {
          ...env,
          SERVICE_LASSO_API_TOKEN: admin,
          LASSO_OBSERVER_TOKEN: observer,
        },
      )
    : fixture(
        process.execPath,
        [join(import.meta.dirname, "http-reference.mjs"), work, catalog],
        { ...env, SERVICE_LASSO_LOCAL_ADMIN_TOKEN: admin },
      );
  children.push(owner);
  return owner.ready;
}
async function get(origin, suffix, key = admin) {
  const res = await fetch(origin + "/api/diagnostics/bundle" + suffix, {
    headers: { "x-service-lasso-admin-token": key },
    signal: AbortSignal.timeout(10000),
  });
  const body = await res.text();
  assert.ok(!body.includes(canary));
  if (origin === native) assert.ok(!body.includes(root));
  const data = JSON.parse(body);
  return [res.status, data.data ?? data];
}
const fields =
  "id name description version enabled role dependencies dependents ports urlKeys envKeys globalenvKeys".split(
    " ",
  );
function project(b) {
  return b.services
    .map(({ serviceId, manifest: m }) => ({
      serviceId,
      manifest: Object.fromEntries(fields.map((k) => [k, m[k]])),
    }))
    .sort((a, b) => a.serviceId.localeCompare(b.serviceId));
}
let native;
let passed = false;
try {
  native = await launch(true);
  const reference = await launch(false);
  for (const suffix of ["", "?serviceId=base", "?serviceId=d%65mo"]) {
    const [sa, a] = await get(native, suffix),
      [sb, b] = await get(reference, suffix);
    assert.equal(sa, 200);
    assert.equal(sb, 200);
    assert.deepEqual(a.scope, b.scope);
    assert.equal(a.runtime.serviceCount, suffix ? 1 : 4);
    assert.equal(a.runtime.serviceCount, b.runtime.serviceCount);
    assert.deepEqual(project(a), project(b));
  }
  assert.equal((await get(native, "", observer))[0], 403);
  // The old owner maps unknown service errors to 500. Preserve the native 404.
  assert.equal((await get(native, "?serviceId=unknown"))[0], 404);
  assert.equal((await get(reference, "?serviceId=unknown"))[0], 500);
  native = await launch(true, true);
  const [status, filtered] = await get(native, "?serviceId=base");
  assert.equal(status, 200);
  const m = filtered.services[0].manifest;
  assert.equal(m.description, null);
  assert.equal(m.role, null);
  assert.deepEqual(m.ports, { OK: 8123 });
  assert.equal(m.version, "[REDACTED]");
  passed = true;
} finally {
  const closed = await Promise.all(children.map((owner) => owner.close()));
  assert.ok(closed.every(Boolean));
  if (passed) await rm(root, { recursive: true, force: true });
}
console.log(JSON.stringify({ paired: 3, unknown: 2, observerDenied: true }));
