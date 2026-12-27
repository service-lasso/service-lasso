import { isDeepStrictEqual } from "node:util";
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
const root = await mkdtemp(join(tmpdir(), "sl2497-")),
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
      LASSO_BROWSER_SESSION_TTL_SECONDS: "2",
      LASSO_MCP_READ_TOKEN: mcp,
      LASSO_BROKER_STATUS_TOKEN: token,
      LASSO_BROKER_STATUS_TARGET: "unix:" + socket,
    },
  );
  const api = await gateway.ready;
  const suffix = "/api/services/%40secretsbroker/operations/events";
  const fixtureRows = [0, 1, 2].map((i) => ({
    id: "event-" + i,
    ts: "2026-01-01T00:00:0" + i + "Z",
    family: "audit_recorded",
    operation: "read_metadata",
    refHash: "sha256:" + "a".repeat(64),
    refPrefix: "demo/public",
    severity: "info",
    outcome: "ready",
    serviceId: "demo",
  }));
  await writeFile(
    env.SECRETSBROKER_EVENTS_PATH,
    fixtureRows.map((r) => JSON.stringify(r)).join("\n") + "\n",
    { mode: 0o600 },
  );
  const { matchBrokerManagementProxyRoute } =
    await import("../../../dist/server/index.js");
  const { request } = await import("node:http");
  const query = "?limit=1&serviceId=demo&operation=read_metadata";
  async function read(actor, params = query, encoded = true, abandon = false) {
    const target =
      api + (encoded ? suffix : suffix.replace("%40", "@")) + params;
    const response = await fetch(target, {
      headers: {
        ...(actor ? { "x-service-lasso-admin-token": actor } : {}),
        connection: "close",
      },
      signal: AbortSignal.timeout(8000),
    });
    if (abandon) {
      assert.equal(response.status, 200);
      await response.body.cancel();
      return;
    }
    const text = await response.text();
    for (const v of [
      token,
      admin,
      observer,
      mcp,
      env.SECRETSBROKER_MASTER_KEY,
      env.SECRETSBROKER_LAUNCH_IDENTITY_SIGNING_KEY,
    ])
      assert.ok(!text.includes(v), "credential leak");
    const body = JSON.parse(text);
    if (response.status === 200) {
      assert.equal(response.headers.get("cache-control"), "no-store");
      const route = matchBrokerManagementProxyRoute("GET", new URL(target));
      assert.equal(route.permission, "workspace:read");
      const expected = await new Promise((resolve, reject) => {
        const req = request(
          {
            socketPath: socket,
            path: route.brokerPath,
            headers: { "x-secretsbroker-token": token },
            signal: AbortSignal.timeout(5000),
          },
          (res) => {
            let raw = "";
            res.on("data", (b) => {
              raw += b;
              if (raw.length > 1048576) res.destroy(new Error("oversize"));
            });
            res.on("error", reject);
            res.on("end", () => {
              try {
                assert.equal(res.statusCode, 200);
                resolve(JSON.parse(raw));
              } catch (e) {
                reject(e);
              }
            });
          },
        );
        req.on("error", reject);
        req.end();
      });
      assert.ok(
        JSON.stringify({ ...expected, generatedAt: null }) ===
          JSON.stringify({ ...body, generatedAt: null }) ||
          isDeepStrictEqual(
            { ...expected, generatedAt: null },
            { ...body, generatedAt: null },
          ),
        "peer projection differs",
      );
    }
    return { status: response.status, body };
  }
  async function post(path, body, actor) {
    const response = await fetch(api + "/api/runtime/auth/" + path, {
      method: "POST",
      headers: {
        "content-type": "application/json",
        ...(actor ? { "x-service-lasso-admin-token": actor } : {}),
      },
      body: JSON.stringify(body),
      signal: AbortSignal.timeout(8000),
    });
    assert.equal(response.status, 200);
    return response.json();
  }
  assert.equal((await read(observer)).status, 503);
  let cursor, sample;

  for (let attempt = 0; attempt < 2; attempt++) {
    peer = spawn(
      binary,
      ["serve", "--transport", "unix-socket", "--unix-socket", socket],
      { env, cwd: root, stdio: "ignore" },
    );
    peer.on("error", () => {});
    closed = new Promise((resolve) => peer.once("close", () => resolve(true)));
    let page;
    for (let n = 0; n < 60; n++) {
      page = await read(observer);
      if (page.status !== 503 || peer.exitCode !== null) break;
      await delay(100);
    }
    assert.equal(page.status, 200);
    sample = page.body;
    assert.equal(page.body.events[0].id, "event-0");
    assert.equal(page.body.nextCursor, "1");
    if (!attempt) cursor = page.body.nextCursor;
    else {
      const resumed = await read(admin, query + "&cursor=" + cursor, false);
      assert.equal(resumed.body.events[0].id, "event-1");
      const end = await read(
        observer,
        query + "&cursor=" + resumed.body.nextCursor,
      );
      assert.equal(end.body.events[0].id, "event-2");
      assert.equal(end.body.nextCursor, undefined);
    }
    for (let n = 0; n < 5; n++) await read(observer, query, true, true);
    assert.equal((await read(null)).status, 401);
    assert.equal((await read(mcp)).status, 401);
    for (const params of [
      "?limit=0",
      "?limit=201",
      "?limit=1&limit=2",
      "?unknown=x",
      "?cursor=-1",
      "?serviceId=x%0A",
      "?since=bad",
    ])
      assert.equal((await read(observer, params)).status, 400);
    const session = (await post("local", { method: "token", token: admin }))
      .session.token;
    assert.equal((await read(session)).status, 200);
    await post("logout", {}, session);
    assert.equal((await read(session)).status, 401);
    assert.equal(
      (await read(admin, query + "&since=2026-01-01T00%3A00%3A02Z")).body
        .events[0].id,
      "event-2",
    );
    assert.ok(await stop());
    assert.equal((await read(observer)).status, 503);
  }
  // Simulate a slow enrolled peer with the exact previously accepted page.
  // Denial must win even when a valid response is already in flight.
  const { createServer } = await import("node:http");
  const { once } = await import("node:events");
  const held = createServer();
  const listening = once(held, "listening", {
    signal: AbortSignal.timeout(3000),
  });
  held.listen(socket);
  try {
    await listening;
    for (const mode of ["logout", "expiry", "valid", "malformed"]) {
      const current = (await post("local", { method: "token", token: admin }))
        .session.token;
      const seen = once(held, "request", { signal: AbortSignal.timeout(3000) });
      const pending = fetch(api + suffix + query, {
        headers: { "x-service-lasso-admin-token": current },
        signal: AbortSignal.timeout(7000),
      });
      pending.catch(() => {});
      const [incoming, reply] = await seen;
      assert.equal(incoming.method, "GET");
      if (mode === "logout") await post("logout", {}, current);
      if (mode === "expiry") await delay(2200);
      reply.setHeader("content-type", "application/json");
      reply.end(
        JSON.stringify(
          mode === "malformed"
            ? { ...sample, secretValue: "hidden-private-2497" }
            : sample,
        ),
      );
      const response = await pending;
      const text = await response.text();
      assert.equal(
        response.status,
        mode === "valid" ? 200 : mode === "malformed" ? 503 : 401,
      );
      assert.equal(text.includes("event-0"), mode === "valid");
      assert.ok(!text.includes("hidden-private-2497"));
    }
  } finally {
    held.closeAllConnections();
    await new Promise((resolve) => held.close(resolve));
  }
  passed = true;
} finally {
  const stopped = await stop(),
    clean = !gateway || (await gateway.close());
  if (passed && stopped && clean)
    await rm(root, { recursive: true, force: true });
  else console.error("Retained private event fixture " + root);
  assert.ok(stopped && clean);
}
console.log(
  JSON.stringify({
    ok: true,
    trial: process.argv[3],
    pages: 3,
    restarted: true,
    abandoned: 10,
    revoked: true,
  }),
);
