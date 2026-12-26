import assert from "node:assert/strict";
import { mkdir, mkdtemp, writeFile, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, isAbsolute, dirname } from "node:path";
import { randomBytes } from "node:crypto";
import { fixture } from "./http-fixtures.mjs";
import { getServiceRuntimeLogPaths } from "../../dist/runtime/operator/logs.js";
const bin = process.argv[2];
assert.ok(bin && isAbsolute(bin));
const root = await mkdtemp(join(tmpdir(), "sl-logs-"));
const admin = randomBytes(32).toString("hex"),
  observer = randomBytes(32).toString("hex");
const env = {
  ...process.env,
  HOME: root,
  USERPROFILE: root,
  XDG_STATE_HOME: root,
  XDG_CONFIG_HOME: root,
};
for (const k of Object.keys(env))
  if (/^(LASSO_|SERVICE_LASSO_)/.test(k)) delete env[k];
Object.assign(env, {
  SERVICE_LASSO_LOCAL_ADMIN_TOKEN: admin,
  SERVICE_LASSO_INSTANCE_REGISTRY_PATH: join(root, "instances.json"),
  SERVICE_LASSO_HOST_PORT_REGISTRY_PATH: join(root, "ports.json"),
});
const children = [];
let ok = false;
async function open(cmd, args, settings) {
  const c = fixture(cmd, args, settings);
  children.push(c);
  return await c.ready;
}
const read = "/api/logs/read?service=demo",
  info = "/api/services/log-info?service=demo",
  search = "/api/logs/search?service=demo";
let api;
async function req(origin, path, expected = 200, token = admin, body) {
  const r = await fetch(origin + path, {
    method: body ? "POST" : "GET",
    headers: {
      "content-type": "application/json",
      ...(token
        ? origin === api
          ? { authorization: "Bearer " + token }
          : { "x-service-lasso-admin-token": token }
        : {}),
    },
    body: body ? JSON.stringify(body) : undefined,
    signal: AbortSignal.timeout(10000),
  });
  assert.equal(r.status, expected, path);
  const text = await r.text();
  if (origin === api)
    for (const forbidden of [root, admin, observer, bin])
      assert.ok(!text.includes(forbidden));
  return JSON.parse(text);
}
try {
  const catalog = join(root, "catalog"),
    refCatalog = join(root, "ref-catalog"),
    work = join(root, "work"),
    refWork = join(root, "ref-work");
  for (const dir of [work, refWork]) await mkdir(dir, { mode: 0o700 });
  for (const dir of [catalog, refCatalog])
    for (const [id, mode] of [
      ["demo", "capture"],
      ["overflow", "metrics-lines"],
    ]) {
      await mkdir(join(dir, id), { recursive: true });
      await writeFile(
        join(dir, id, "service.json"),
        JSON.stringify({
          id,
          name: id,
          description: "Generated log streams",
          executable: join(bin, "lasso-process-fixture"),
          args: [mode],
        }),
      );
    }
  api = await open(
    join(bin, "lasso-gateway"),
    [
      work,
      catalog,
      join(bin, "lasso-process-custodian"),
      join(bin, "lasso-api"),
    ],
    {
      ...env,
      PATH: "",
      SERVICE_LASSO_API_TOKEN: admin,
      LASSO_OBSERVER_TOKEN: observer,
    },
  );
  await req(api, read, 401, null);
  await req(api, read, 403, observer);
  assert.equal((await req(api, info)).available, false);
  for (const id of ["demo", "overflow"])
    await req(api, "/api/services/" + id + "/start", 200, admin, {
      confirm: true,
    });
  let page;
  for (let i = 0; i < 100; i++) {
    page = await req(api, read);
    if (page.totalLines === 3) break;
    await new Promise((r) => setTimeout(r, 30));
  }
  assert.equal(page.totalLines, 3);
  assert.deepEqual(page.entries.map((e) => e.message).sort(), [
    "diagnostic",
    "last",
    "split output",
  ]);
  assert.deepEqual(page.entries.map((e) => e.stream).sort(), [
    "stderr",
    "stdout",
    "stdout",
  ]);
  const paths = getServiceRuntimeLogPaths(join(refCatalog, "demo"));
  await mkdir(dirname(paths.logPath), { recursive: true });
  await writeFile(paths.stdoutPath, "split output\nlast\n");
  await writeFile(paths.stderrPath, "diagnostic\n");
  await writeFile(
    paths.logPath,
    page.entries
      .map((e) => JSON.stringify({ level: e.stream, message: e.message }))
      .join("\n") + "\n",
  );
  const ref = await open(
    process.execPath,
    [join(import.meta.dirname, "http-reference.mjs"), refWork, refCatalog],
    { ...env, SERVICE_LASSO_WORKSPACE_ROOT: refWork },
  );
  for (const path of [
    info,
    read,
    read + "&type=stdout&limit=1",
    read + "&type=stdout&cursor=1",
    read + "&type=stderr",
    search + "&q=O&limit=1",
    search + "&type=stdout&q=Output",
    search + "&q=%EF%BB%BFlast%EF%BB%BF",
    search + "&q=stderr",
    search + "&q=O&cursor=1",
    read + "&limit=1",
    read + "&before=2",
  ]) {
    const actual = await req(api, path),
      old = await req(ref, path); // Native capture has logical paths and an opaque run identity.
    const projection = (value) =>
      JSON.parse(
        JSON.stringify(value, (key, v) =>
          ["path", "runId"].includes(key) ? undefined : v,
        ),
      );
    assert.deepEqual(projection(actual), projection(old), path);
  }
  for (const suffix of [
    "&source=file",
    "&type=archive",
    "&service=other",
    "&path=private",
    "&before=1&cursor=2",
  ])
    await req(api, read + suffix, 400);
  for (const suffix of [
    "&q=x&includeArchives=true",
    "&q=%EF%BB%BF",
    "&q=token%3Dprivate",
  ])
    await req(api, search + suffix, 400);
  await req(api, "/api/logs/read?service=absent", 404);
  await req(api, "/api/logs/read?service=overflow", 410);
  await req(api, "/api/logs/search?service=overflow&q=record", 410);
  const login = await req(api, "/api/runtime/auth/local", 200, null, {
    method: "token",
    token: admin,
  });
  const session = login.session.token;
  await req(api, search + "&q=last", 200, session);
  await req(api, "/api/runtime/auth/logout", 200, session, {});
  await req(api, read, 401, session);
  ok = true;
} finally {
  const stopped = await Promise.all(children.map((c) => c.close()));
  assert.ok(stopped.every(Boolean));
  if (ok) await rm(root, { recursive: true, force: true });
}
console.log(
  JSON.stringify({
    ok: true,
    trial: process.argv[3],
    reference: true,
    search: true,
    expired: true,
    logout: true,
  }),
);
