// Generated writable editor. No Node or Go in the native process PATH.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { randomBytes } from "node:crypto";
import {
  mkdir,
  mkdtemp,
  lstat,
  readdir,
  readFile,
  rm,
  writeFile,
} from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, isAbsolute } from "node:path";
import { fixture } from "./http-fixtures.mjs";
const bin = process.argv[2];
const compatible = process.argv[4] === "--compatible";
assert.ok(
  process.argv.length <= 4 || (compatible && process.argv.length === 5),
);
if (process.argv[3]) assert.ok(isAbsolute(process.argv[3]));
async function snapshot(dir) {
  const files = {};
  for (const name of (await readdir(dir)).sort()) {
    const path = join(dir, name);
    const info = await lstat(path);
    assert.ok(info.isDirectory() || info.isFile());
    files[name] = info.isDirectory()
      ? await snapshot(path)
      : await readFile(path);
  }
  return files;
}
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
  const list = base + "config/backups",
    drift = base + "config/drift";
  const first = await call(list, 200);
  assert.deepEqual(first.revisions, []);
  await call(list, 401, undefined, null);
  await call(list, 403, undefined, observer);
  await call(list + "?limit=26", 400);
  await call(list + "?limit=1&limit=2", 400);
  await call(list + "?cursor=invalid", 400);
  await call(list + "/unknown/diff", 404);
  const report = await call(drift, 200);
  assert.equal(report.summary.missing, 1);
  assert.equal(report.files[0].path, "runtime/demo.ini");
  assert.equal(report.files[0].desiredPreview, null);
  const edit = async (name) => {
    const path = api + "/api/services/demo/config";
    const headers = { authorization: "Bearer " + admin };
    const response = await fetch(path, { headers });
    assert.equal(response.status, 200);
    const current = await response.json();
    const result = await fetch(path, {
      method: "PUT",
      headers: {
        ...headers,
        "content-type": "application/json",
        "idempotency-key": "history-" + name,
      },
      body: JSON.stringify({
        content: JSON.stringify({ ...manifest, name }),
        expectedRevision: current.revision,
        expectedHash: current.hash,
      }),
    });
    assert.equal(result.status, 200);
  };
  await edit("Second");
  await edit("Third");
  const page = await call(list + "?limit=1", 200);
  const row = page.revisions[0];
  assert.equal(page.revisions.length, 1);
  assert.equal(row.currentHash, page.currentHash);
  assert.equal(row.actor, "native-owner");
  assert.equal(row.content, undefined);
  assert.equal(row.path, undefined);
  assert.ok(page.page.nextCursor);
  const more =
    list + "?limit=1&cursor=" + encodeURIComponent(page.page.nextCursor);
  const second = await call(more, 200);
  assert.equal(second.page.nextCursor, null);
  assert.equal(second.revisions[0].previousHash, first.currentHash);
  assert.equal(second.revisions[0].currentHash, row.previousHash);
  const diffPath = list + "/" + row.revisionId + "/diff";
  const diff = await call(diffPath, 200);
  assert.equal(diff.backupHash, row.previousHash);
  assert.ok(
    diff.lines.some((x) => x.kind === "removed" && x.text.includes("Second")),
  );
  assert.ok(
    diff.lines.some((x) => x.kind === "added" && x.text.includes("Third")),
  );
  assert.ok(!JSON.stringify(diff).includes("lasso-process-fixture"));
  await call(diffPath + "?limit=1", 400);
  await edit("Fourth");
  await call(more, 409);
  const old = await call(list + "?limit=1", 200);
  assert.equal(await child.close(), true);
  child = null;
  await start();
  await call(list + "?cursor=" + encodeURIComponent(old.page.nextCursor), 409);
  assert.deepEqual(
    (await call(list, 200)).revisions.map((r) => r.revisionId),
    [
      old.revisions[0].revisionId,
      row.revisionId,
      second.revisions[0].revisionId,
    ],
  );
  const definition = async () =>
    (await call(base.slice(0, -1), 200)).summary.definitionRevision;
  const restore = list + "/" + second.revisions[0].revisionId + "/restore/";
  // A successful login commits an audit generation. Issue the peer session before the tested grant.
  let other;
  if (!compatible) {
    const auth = await fetch(api + "/api/runtime/auth/local", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ method: "token", token: admin }),
    });
    assert.equal(auth.status, 200);
    other = (await auth.json()).session.token;
    assert.ok(other && other !== admin);
  }
  const expectedRevision = await definition();
  assert.ok(expectedRevision);
  await call(restore + "preview", 409, { expectedRevision: "stale" });
  await call(restore + "preview", 400, {
    expectedRevision,
    content: "private-note",
  });
  await call(restore + "preview", 403, { expectedRevision }, observer);
  const preview = await call(restore + "preview", 200, { expectedRevision });
  assert.equal(preview.backupHash, first.currentHash);
  assert.equal(preview.currentHash, old.currentHash);
  assert.ok(preview.diffSummary.removed > 0);
  const proof = {
    planId: preview.planId,
    expectedRevision,
    confirmationId: preview.confirmation.id,
    confirmationResponse: preview.confirmation.phraseKey,
    idempotencyKey: "restore-once",
  };
  const execute = restore + "execute";
  const wrong = list + "/" + row.revisionId + "/restore/execute";
  await call(execute, 409, { ...proof, confirmationResponse: "wrong" });
  await call(wrong, 409, proof);
  if (!compatible) await call(execute, 409, proof, other);
  assert.equal((await call(list, 200)).currentHash, old.currentHash);
  const accepted = await call(execute, 200, proof);
  assert.equal(accepted.operation.actionId, "service_configure");
  assert.equal(accepted.operation.status, "succeeded");
  const op = "/api/operator/v2/operations/" + accepted.operation.operationId;
  assert.deepEqual((await call(op, 200)).operation, accepted.operation);
  if (!compatible) await call(op, 404, undefined, other);
  await call(wrong, 409, proof);
  assert.deepEqual(await call(execute, 200, proof), accepted);
  const restored = await call(list, 200);
  assert.equal(restored.currentHash, first.currentHash);
  assert.equal(restored.revisions.length, 4);
  assert.deepEqual(
    JSON.parse(await readFile(join(catalog, "demo", "service.json"), "utf8")),
    manifest,
  );
  assert.equal(await child.close(), true);
  child = null;
  if (process.argv[3] && !compatible) {
    const previous = process.argv[3];
    const before = await snapshot(root);
    const denied = spawnSync(
      join(previous, "lasso-gateway"),
      [
        workspace,
        catalog,
        join(previous, "lasso-process-custodian"),
        join(previous, "lasso-api"),
      ],
      {
        env: { ...identity, LASSO_WRITABLE_CATALOG: "1" },
        timeout: 10000,
        encoding: "utf8",
      },
    );
    assert.equal(denied.error, undefined);
    assert.equal(denied.signal, null);
    assert.equal(denied.status, 1);
    assert.equal(denied.stdout, "");
    assert.match(
      denied.stderr,
      /^Error: unknown field `login_audit`, expected /,
    );
    assert.ok(
      (await import("node:util")).isDeepStrictEqual(
        before,
        await snapshot(root),
      ),
      "prior reader changed durable files",
    );
  } else if (compatible) {
    const previous = process.argv[3];
    child = fixture(
      join(previous, "lasso-gateway"),
      [
        workspace,
        catalog,
        join(previous, "lasso-process-custodian"),
        join(previous, "lasso-api"),
      ],
      { ...identity, LASSO_WRITABLE_CATALOG: "1" },
    );
    api = await child.ready;
    const oldRead = await fetch(api + "/api/services/demo/config", {
      headers: { authorization: "Bearer " + admin },
    });
    assert.equal(oldRead.status, 200);
    const saved = await oldRead.json();
    assert.equal(saved.hash, first.currentHash);
    assert.equal(saved.backupCount, 4);
    assert.equal(await child.close(), true);
    child = null;
  }
  await start();
  assert.deepEqual(await call(execute, 200, proof), accepted);
  assert.deepEqual(await call(list, 200), restored);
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
    history: true,
    restore: true,
    previousReader: compatible,
    peerDenied: !compatible,
    auditRefusedUnchanged: Boolean(process.argv[3]) && !compatible,
    backups: 4,
    replay: true,
    diff: true,
    drift: true,
    stale: true,
    restart: true,
    qualified: false,
  }),
);
