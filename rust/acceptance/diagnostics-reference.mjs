// #2550. Independent owners and workspaces, shared public manifest inputs.
import { spawnSync } from "node:child_process";
import assert from "node:assert/strict";
import { randomBytes } from "node:crypto";
import {
  chmod,
  mkdir,
  mkdtemp,
  rm,
  writeFile,
  rename,
  symlink,
  unlink,
  readFile,
} from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, isAbsolute } from "node:path";
import { fixture } from "./http-fixtures.mjs";
import { writeServiceHealthHistory } from "../../dist/runtime/health/history.js";
// Match owner-only catalog custody even on a group-writable developer umask.
process.umask(0o077);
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
    if (!unsafe && id === "demo") {
      const logs = join(catalog, id, "logs", "runtime");
      await mkdir(logs, { recursive: true });
      for (const stream of ["service", "stdout", "stderr"]) {
        const lines = Array.from({ length: 47 }, (_, i) => stream + "-" + i);
        await writeFile(join(logs, stream + ".log"),
          lines.join("\r\n \n") + "\nBearer " + canary + "\n");
      }
    }
    if (!unsafe) {
      const statuses =
        id === "base"
          ? [false, true, false]
          : id === "client"
            ? []
            : [true, false];
      const instant = (n) =>
        new Date(Date.UTC(2026, 0, 1, 0, 0, n)).toISOString();
      await writeServiceHealthHistory(
        { serviceRoot: join(catalog, id), manifest: { id } },
        {
          serviceId: id,
          updatedAt: instant(4),
          transitions: statuses.map((healthy, n) => ({
            serviceId: id,
            at: instant(n),
            reason: healthy ? "healthcheck_passed" : "healthcheck_failed",
            status: healthy ? "healthy" : "unhealthy",
            checkType: "process",
            observed: { type: "process", path: native ? canary : "ignored" },
            detail: native ? canary : "ignored",
          })),
        },
      );
    }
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
    const row = a.services.find((item) => item.serviceId === "demo");
    if (suffix !== "?serviceId=base") {
      const old = b.services.find((item) => item.serviceId === "demo");
      assert.equal(row.logSource, "previous-runtime");
      assert.deepEqual(row.logs, old.logs.map((item) => ({ ...item, path: null })));
      assert.deepEqual(row.logs.map((item) => item.type), ["service","stdout","stderr"]);
      for (const stream of row.logs) {
        assert.equal(stream.totalLines, 48);
        assert.equal(stream.lines.length, 40);
        assert.equal(stream.lines.at(-1), "[REDACTED]");
      }
    }
    const safe = (v) =>
      JSON.parse(
        JSON.stringify(v, (k, x) =>
          k === "observed" || k === "detail" ? undefined : x,
        ),
      );
    assert.ok(!a.unavailable.includes("healthRegression"));
    assert.deepEqual(a.healthRegression, safe(b.healthRegression));
    for (const row of a.services)
      assert.deepEqual(
        row.healthRegression,
        safe(
          b.services.find((x) => x.serviceId === row.serviceId)
            .healthRegression,
        ),
      );
  }
  assert.equal((await get(native, "", observer))[0], 403);
  // The old owner maps unknown service errors to 500. Preserve the native 404.
  assert.equal((await get(native, "?serviceId=unknown"))[0], 404);
  assert.equal((await get(reference, "?serviceId=unknown"))[0], 500);
  const stream = join(root, "native", "catalog", "demo", "logs", "runtime", "stdout.log");
  const saved = await readFile(stream);
  const stopped = async () => {
    const [code, bundle] = await get(native, "?serviceId=demo");
    assert.equal(code, 200);
    return bundle.services[0].logs;
  };
  await unlink(stream);
  assert.deepEqual((await stopped()).map((item) => item.type), ["service", "stderr"]);
  await symlink("service.log", stream);
  assert.equal(await stopped(), null);
  await unlink(stream);
  await writeFile(stream, Buffer.alloc(1048577));
  assert.equal(await stopped(), null);
  await writeFile(stream, "-----BEGIN PRIVATE KEY-----\n" + (canary + "\n").repeat(45) +
    "-----END PRIVATE KEY-----\n");
  assert.ok((await stopped())[1].lines.every((line) => line === "[REDACTED]"));
  await writeFile(stream, saved);
  const file = join(root, "native", "catalog", "demo", ".state", "health.json");
  const prior = await readFile(file);
  async function unavailable() {
    const [status, bundle] = await get(native, "");
    assert.equal(status, 200);
    assert.ok(bundle.unavailable.includes("healthRegression"));
    assert.ok(!Object.hasOwn(bundle, "healthRegression"));
    assert.ok(
      bundle.services.every((row) => !Object.hasOwn(row, "healthRegression")),
    );
    const [selected, base] = await get(native, "?serviceId=base");
    assert.equal(selected, 200);
    assert.equal(base.healthRegression.serviceCount, 1);
  }
  await rename(file, file + ".held");
  await unavailable();
  await symlink(file + ".held", file);
  await unavailable();
  await unlink(file);
  await writeFile(file, "{");
  await unavailable();
  await writeFile(
    file,
    JSON.stringify({ ...JSON.parse(prior), serviceId: "other" }),
  );
  await unavailable();
  await writeFile(file, prior);
  await chmod(file, 0o660);
  await unavailable();
  await chmod(file, 0o600);
  assert.equal((await get(native, ""))[1].healthRegression.serviceCount, 4);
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
console.log(
  JSON.stringify({
    paired: 3,
    histories: 3,
    previousRuntimeLogs: 2,
    logControls: 4,
    invalidSources: 5,
    unknown: 2,
    observerDenied: true,
  }),
);
