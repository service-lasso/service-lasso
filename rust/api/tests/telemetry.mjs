// Generated Linux peer and private IPC. The browser journey is tracked by #2317.
import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import { randomBytes } from "node:crypto";
import { mkdir, mkdtemp, writeFile, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, isAbsolute } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { fixture, bounded } from "../../acceptance/http-fixtures.mjs";
const bin = process.argv[2];
assert.ok(isAbsolute(bin) && process.platform === "linux");
const key = () => randomBytes(32).toString("base64url");
const root = await mkdtemp(join(tmpdir(), "sl2321-")),
  workspace = join(root, "work"),
  catalog = join(root, "catalog"),
  socket = join(root, "broker.sock");
const token = key(),
  admin = key(),
  observer = key(),
  mcp = key();
const env = {
  PATH: "",
  SECRETSBROKER_MODE: "production",
  SECRETSBROKER_STATE: "ready",
  SECRETSBROKER_MASTER_KEY: key(),
  SECRETSBROKER_API_TOKEN: token,
  SECRETSBROKER_LAUNCH_IDENTITY_SIGNING_KEY: key(),
  SECRETSBROKER_STORE_PATH: join(root, "store.json"),
  SECRETSBROKER_AUDIT_PATH: join(root, "audit.jsonl"),
  SECRETSBROKER_EVENTS_PATH: join(root, "events.jsonl"),
};
let gateway,
  peer,
  closed,
  passed = false;
async function stop() {
  if (!peer) return true;
  peer.kill("SIGTERM");
  const graceful = await bounded(closed, 5000, false);
  if (!graceful) {
    peer.kill("SIGKILL");
    if (!(await bounded(closed, 2000, false))) peer.unref();
  }
  peer = null;
  return graceful;
}
try {
  const acquire = spawnSync(
    "python3",
    ["rust/broker/tests/acquire-reference.py", root],
    { timeout: 120000, encoding: "utf8" },
  );
  assert.equal(acquire.status, 0, "pinned Broker acquisition");
  const { binary, release } = JSON.parse(acquire.stdout);
  assert.equal(release, "2026.10.15-3590178");
  assert.equal(binary, join(root, "secretsbroker"));
  assert.equal(
    spawnSync(
      binary,
      [
        "key",
        "initialize",
        "--store",
        env.SECRETSBROKER_STORE_PATH,
        "--audit",
        env.SECRETSBROKER_AUDIT_PATH,
      ],
      { env, cwd: root, timeout: 10000 },
    ).status,
    0,
  );
  await mkdir(workspace, { mode: 0o700 });
  await mkdir(join(catalog, "demo"), { recursive: true });
  await writeFile(
    join(catalog, "demo/service.json"),
    JSON.stringify({
      id: "demo",
      name: "Demo",
      executable: join(bin, "lasso-process-fixture"),
      args: ["sleep"],
    }),
  );
  gateway = fixture(
    join(bin, "lasso-gateway"),
    [
      workspace,
      catalog,
      join(bin, "lasso-process-custodian"),
      join(bin, "lasso-api"),
    ],
    {
      PATH: "",
      SERVICE_LASSO_API_TOKEN: admin,
      LASSO_OBSERVER_TOKEN: observer,
      LASSO_MCP_READ_TOKEN: mcp,
      LASSO_BROKER_STATUS_TOKEN: token,
      LASSO_BROKER_STATUS_TARGET: "unix:" + socket,
    },
  );
  const api = await gateway.ready;
  async function read(actor, encoded = true) {
    const res = await fetch(
      api +
        "/api/services/" +
        (encoded ? "%40" : "@") +
        "secretsbroker/operations/telemetry",
      {
        headers: actor ? { authorization: "Bearer " + actor } : {},
        signal: AbortSignal.timeout(8000),
      },
    );
    const text = await res.text();
    for (const secret of [
      token,
      env.SECRETSBROKER_MASTER_KEY,
      env.SECRETSBROKER_LAUNCH_IDENTITY_SIGNING_KEY,
      root,
    ])
      assert.ok(!text.includes(secret));
    if (res.status === 200) {
      assert.equal(res.headers.get("cache-control"), "no-store");
      const v = JSON.parse(text);
      assert.equal(
        v.contractVersion,
        "service-lasso.secretsbroker.telemetry-preview.v1",
      );
      assert.equal(v.safety.valueMaterialIncluded, false);
      assert.ok(Array.isArray(v.counters.operations));
      assert.equal(v.exporter, undefined);
      assert.equal(v.signals, undefined);
    }
    return res.status;
  }
  assert.equal(await read(observer), 503);
  for (let attempt = 0; attempt < 2; attempt++) {
    peer = spawn(
      binary,
      ["serve", "--transport", "unix-socket", "--unix-socket", socket],
      { env, cwd: root, stdio: "ignore" },
    );
    peer.on("error", () => {});
    closed = new Promise((resolve) => peer.once("close", () => resolve(true)));
    let status;
    for (let n = 0; n < 50; n++) {
      status = await read(observer);
      if (status !== 503 || peer.exitCode !== null) break;
      await delay(100);
    }
    assert.equal(status, 200);
    assert.equal(await read(admin, false), 200);
    assert.equal(await read(null), 401);
    assert.equal(await read(mcp), 401);
    assert.ok(await stop());
    assert.equal(await read(observer), 503);
  }
  passed = true;
} finally {
  const stopped = await stop(),
    clean = !gateway || (await gateway.close());
  if (passed && stopped && clean)
    await rm(root, { recursive: true, force: true });
  else console.error("Retained owned telemetry fixture " + root);
  assert.ok(stopped && clean);
}
console.log("PASS pinned Broker telemetry, denial, unavailable and restart");
