// Generated Linux workspaces only. The start and shutdown must exercise one actual owner.
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { randomBytes } from "node:crypto";
import { once } from "node:events";
import { mkdtemp, mkdir, readFile, writeFile, rm } from "node:fs/promises";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { createInterface } from "node:readline";
import { setTimeout as pause } from "node:timers/promises";
import { fixture, bounded } from "./http-fixtures.mjs";
const bin = resolve(process.argv[2]),
  tool = (n) => join(bin, "lasso-" + n);
async function vacant(port) {
  const listener = createServer();
  listener.listen(port, "127.0.0.1");
  await once(listener, "listening");
  const n = listener.address().port;
  listener.close();
  await once(listener, "close");
  return n;
}
async function trial(terminate, retrying) {
  const root = await mkdtemp(join(tmpdir(), "readiness-stop-"));
  const work = join(root, "workspace"),
    services = join(root, "services"),
    marker = join(root, "requested");
  const args = [work, services, tool("process-custodian"), tool("api")];
  const key = randomBytes(32).toString("hex");
  const env = {
    PATH: "",
    SERVICE_LASSO_API_TOKEN: key,
    LASSO_OBSERVER_TOKEN: randomBytes(32).toString("hex"),
  };
  const headers = { authorization: "Bearer " + key };
  const port = await vacant(0);
  await mkdir(work, { mode: 0o700 });
  await mkdir(join(services, "demo"), { recursive: true });
  await writeFile(
    join(services, "demo", "service.json"),
    JSON.stringify({
      id: "demo",
      name: "Demo",
      executable: tool("process-fixture"),
      args: ["stall-http", String(port), marker],
      ports: { service: port },
      healthchecks: [
        {
          type: "http",
          url: "http://127.0.0.1:${SERVICE_PORT}/health",
          timeout: retrying ? 200 : 5000,
          start_period: 350,
          interval: 4000,
          retries: 2,
        },
      ],
    }),
  );
  const child = spawn(tool("gateway"), args, {
    env,
    stdio: ["pipe", "pipe", "inherit"],
  });
  const closed = once(child, "close");
  const lines = createInterface({ input: child.stdout });
  let ok = false;
  try {
    const [line] = await bounded(once(lines, "line"), 15000, []);
    const { api } = JSON.parse(line);
    assert.match(api, /^http:\/\/127\.0\.0\.1:\d+$/);
    const pending = fetch(api + "/api/services/demo/start", {
      method: "POST",
      headers: { ...headers, "content-type": "application/json" },
      body: '{"confirm":true}',
      signal: AbortSignal.timeout(12000),
    }).then(
      async (r) => {
        await r.text();
        return r.status;
      },
      () => null,
    );
    const deadline = performance.now() + 8000;
    while (
      performance.now() < deadline &&
      !(await readFile(marker, "utf8").catch(() => null))
    )
      await pause(20);
    assert.equal(await readFile(marker, "utf8"), "requested");
    await pause(retrying ? 450 : 80);
    const start = performance.now();
    if (terminate) assert.equal(child.kill("SIGTERM"), true);
    else child.stdin.end();
    assert.deepEqual(await bounded(closed, 10000, null), [0, null]);
    const ms = performance.now() - start;
    const result = await pending;
    assert.ok(
      result === 409 || result === null,
      "interrupted start must not succeed",
    );
    assert.ok(ms < 2500, "readiness delayed supervisor stop");
    await vacant(port);
    const reopened = fixture(tool("gateway"), args, env);
    try {
      const res = await fetch((await reopened.ready) + "/api/services", {
        headers,
        signal: AbortSignal.timeout(10000),
      });
      assert.equal(res.status, 200);
      const { services: rows } = await res.json();
      assert.equal(rows.length, 1);
      assert.equal(rows[0].lifecycle.running, false);
      await vacant(port);
    } finally {
      assert.equal(await reopened.close(), true);
    }
    ok = true;
    return { terminate, retrying, ms: Math.ceil(ms) };
  } finally {
    lines.close();
    if (child.exitCode === null && child.signalCode === null) {
      child.stdin.end();
      if (!(await bounded(closed, 10000, null))) child.kill("SIGKILL");
    }
    if (ok) await rm(root, { recursive: true });
    else console.error("Retained interrupted supervisor fixture", root);
  }
}
const cases = [];
for (const retry of [true, false])
  for (const signal of [false, true]) cases.push(await trial(signal, retry));
console.log(JSON.stringify({ cases, clean: true }));
