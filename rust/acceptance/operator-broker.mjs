// Isolated fixed management peer. No resolve path or customer workspace.
import assert from "node:assert/strict";
import { randomBytes, createHash } from "node:crypto";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { mkdir, readFile, writeFile, rm, mkdtemp } from "node:fs/promises";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { join, isAbsolute } from "node:path";
import { fixture } from "./http-fixtures.mjs";
import { loadOperatorV2SecretsBrokerRows } from "../../dist/server/operator-v2-secrets-broker.js";
const [bin, probe, pin] = process.argv.slice(2);
assert.ok(isAbsolute(bin));
const key = () => randomBytes(32).toString("hex"),
  admin = key(),
  observer = key(),
  token = key(),
  secret = key();
const root = await mkdtemp(join(tmpdir(), "broker-projection-")),
  catalog = join(root, "services"),
  work = join(root, "work");
const services = [
  { id: "@secretsbroker", name: "Broker" },
  {
    id: "consumer",
    name: "Consumer",
    broker: {
      imports: [
        { namespace: "service/example", ref: "password", as: "PASSWORD" },
      ],
    },
    env: { LOG: "${db.log}", TOKEN: secret },
  },
  { id: "other", name: "Other", env: { LOG: "${db.log}" } },
].map((manifest) => ({
  manifest,
  manifestPath: join(catalog, manifest.id, "service.json"),
}));
const results = [
  "service/example/password",
  "db.log",
  "unused",
  "other.HELLO",
  ...Array.from({ length: 24 }, (_, i) => "service/app/" + i),
].map((ref, i) => ({
  ref,
  state: i === 2 ? "missing" : "present",
  sourceId: "management:edit",
  value: secret,
  path: root,
}));
let mode = "ready",
  calls = 0,
  owner,
  origin,
  done = false;
const server = createServer((req, res) => {
  calls++;
  assert.equal(req.method, "GET");
  assert.equal(req.url, "/v1/management/secrets");
  assert.equal(req.headers["x-secretsbroker-token"], token);
  assert.equal(req.headers.authorization, undefined);
  if (mode === "denied") {
    res.writeHead(403);
    res.end(secret);
    return;
  }
  const rows = mode === "duplicate" ? [...results, results[0]] : results;
  res.end(JSON.stringify({ outcome: "ready", results: rows, value: secret }));
});
const env = {
  PATH: "",
  SERVICE_LASSO_API_TOKEN: admin,
  LASSO_OBSERVER_TOKEN: observer,
};
async function start(enrolled = true) {
  owner = fixture(
    join(bin, "lasso-gateway"),
    [
      work,
      catalog,
      join(bin, "lasso-process-custodian"),
      join(bin, "lasso-api"),
    ],
    enrolled
      ? {
          ...env,
          LASSO_BROKER_STATUS_TARGET: "tcp:" + server.address().port,
          LASSO_BROKER_STATUS_TOKEN: token,
        }
      : env,
  );
  origin = await owner.ready;
}
async function stop() {
  assert.equal(await owner.close(), true);
  owner = null;
}
function safe(text) {
  for (const value of [root, admin, observer, token, secret])
    assert.ok(!text.includes(value));
}
async function get(query = "", status = 200, identity = admin, extra = {}) {
  const res = await fetch(origin + "/api/operator/v2/secrets-broker" + query, {
    headers: { Authorization: "Bearer " + identity, ...extra },
    signal: AbortSignal.timeout(8000),
  });
  const text = await res.text();
  safe(text);
  assert.equal(res.status, status, text.slice(0, 125));
  if (status === 200) {
    assert.equal(res.headers.get("cache-control"), "no-store");
    return JSON.parse(text).data;
  }
}
try {
  server.listen(0, "127.0.0.1");
  await once(server, "listening");
  await mkdir(work, { mode: 0o700 });
  for (const { manifest, manifestPath } of services) {
    await mkdir(join(catalog, manifest.id), { recursive: true });
    await writeFile(manifestPath, JSON.stringify(manifest));
  }
  const reference = await loadOperatorV2SecretsBrokerRows({
    services,
    management: async () => ({
      statusCode: 200,
      body: { outcome: "ready", results },
    }),
  });
  await start(false);
  await get("", 503);
  await stop();
  await start();
  await get("", 403, observer);
  await get("", 403, admin, { Origin: "https://invalid.example" });
  await get("?limit=26", 400);
  await get("?cursor=wrong", 400);
  assert.equal(calls, 0);
  const first = await get();
  assert.equal(first.rows.length, 25);
  const next = "?cursor=" + encodeURIComponent(first.nextCursor);
  mode = "denied";
  const second = await get(next);
  assert.equal(calls, 1);
  assert.deepEqual([...first.rows, ...second.rows], reference);
  await get("", 503);
  mode = "duplicate";
  await get("", 503);
  mode = "ready";
  if (probe) {
    assert.ok(isAbsolute(probe));
    assert.equal(
      createHash("sha256")
        .update(await readFile(probe))
        .digest("hex"),
      pin,
    );
    const child = spawn(probe, ["explorer", "broker"], {
      env: {
        PATH: "",
        FLEET_TEST_ORIGIN: origin,
        FLEET_TEST_ADMIN_TOKEN: admin,
      },
      stdio: ["ignore", "pipe", "pipe"],
      signal: AbortSignal.timeout(15000),
    });
    let out = "",
      err = "";
    child.stdout.on("data", (b) => (out += b));
    child.stderr.on("data", (b) => (err += b));
    const [code] = await once(child, "close");
    safe(out + err);
    assert.equal(code, 0, err);
    const proof = JSON.parse(out);
    assert.equal(proof.count, 28);
    assert.equal(proof.projectionOnly, true);
    assert.deepEqual(
      proof.rows.map((r) => r.id),
      reference.map((r) => r.ref),
    );
  }
  await stop();
  await start();
  await get(next, 409);
  assert.deepEqual((await get()).rows, first.rows);
  await writeFile(
    services[1].manifestPath,
    JSON.stringify({ id: "consumer", name: "Changed" }),
  );
  await get("", 503);
  done = true;
  console.log(
    JSON.stringify({
      rows: reference.length,
      actualRustClient: Boolean(probe),
      peer: "isolated management fixture",
      restart: true,
      driftRefused: true,
    }),
  );
} finally {
  if (owner) await stop();
  server.close();
  server.closeAllConnections();
  if (done) await rm(root, { recursive: true });
  else console.error("Retained failed fixture", root);
}
