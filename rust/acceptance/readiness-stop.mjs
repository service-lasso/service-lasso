// Generated Linux workspaces only. The start and shutdown must exercise one actual owner.
import assert from "node:assert/strict";
import { spawn, execFileSync } from "node:child_process";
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
async function trial(terminate, retrying, loseWorker = false, natural = false, late = false) {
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
      args: [late === "success" ? "trickle-http" : "stall-http", String(port), marker],
      ports: { service: port },
      healthchecks: [
        {
          type: "http",
          url: "http://127.0.0.1:${SERVICE_PORT}/health",
          timeout: retrying ? 200 : 5000,
          start_period: late ? 6500 : 350,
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
    const { api, pid, epoch } = JSON.parse(line);
    assert.match(api, /^http:\/\/127\.0\.0\.1:\d+$/);
    let settled = false;
    const began = performance.now();
    const pending = fetch(api + "/api/services/demo/start", {
      method: "POST",
      headers: { ...headers, "content-type": "application/json" },
      body: '{"confirm":true}',
      signal: AbortSignal.timeout(natural ? 22000 : 14000),
    })
      .then(
        async (r) => {
          await r.text();
          return r.status;
        },
        () => null,
      )
      .finally(() => {
        settled = true;
      });
    const deadline = performance.now() + (late ? 11000 : 8000);
    while (
      performance.now() < deadline &&
      !(await readFile(marker, "utf8").catch(() => null))
    )
      await pause(20);
    assert.equal(await readFile(marker, "utf8"), "requested");
    await pause(retrying ? 450 : 80);
    const before = performance.now();
    const health = await fetch(api + "/api/health", {
      signal: AbortSignal.timeout(1500),
    });
    assert.equal(health.status, 200);
    assert.equal((await health.json()).api.status, "up");
    const healthMs = Math.ceil(performance.now() - before);
    assert.equal(settled, false);
    if (late) assert.ok(performance.now()-began >= 6400);
    if (late === "success") {
      assert.equal(await pending, 200);
      const state=await fetch(api+"/api/services",{headers,signal:AbortSignal.timeout(2000)});
      assert.equal((await state.json()).services[0].lifecycle.running,true);
      child.stdin.end();
      assert.deepEqual(await bounded(closed,10000,null),[0,null]);
      await vacant(port);
      ok=true;
      return {late, healthMs, elapsedMs:Math.ceil(performance.now()-began)};
    }
    if (loseWorker) {
      const recovered = bounded(once(lines, "line"), 5000, []);
      // Pin the kernel task before checking both its owner and executable.
      execFileSync("python3", [
        "-I",
        "-c",
        String.raw`
import os, signal, sys
pid, owner = map(int, sys.argv[1:3])
fd = os.pidfd_open(pid)
if not os.path.samefile(f"/proc/{pid}/exe", sys.argv[3]):
    raise RuntimeError("unexpected worker executable")
with open(f"/proc/{pid}/status") as status:
    if f"PPid:\t{owner}\n" not in status.readlines():
        raise RuntimeError("unexpected worker parent")
signal.pidfd_send_signal(fd, signal.SIGKILL)
`,
        String(pid),
        String(child.pid),
        tool("api"),
      ]);
      assert.equal(await bounded(pending, 2000, null), 409);
      const [event] = await recovered;
      const next = JSON.parse(event);
      assert.equal(next.event, "recovered");
      assert.equal(next.epoch, epoch + 1);
      assert.notEqual(next.pid, pid);
      await vacant(port);
      const check = await fetch(api + "/api/health", {
        signal: AbortSignal.timeout(1500),
      });
      assert.equal(check.status, 200);
      const state = await fetch(api + "/api/services", {
        headers,
        signal: AbortSignal.timeout(1500),
      });
      assert.equal((await state.json()).services[0].lifecycle.running, false);
      child.stdin.end();
      assert.deepEqual(await bounded(closed, 10000, null), [0, null]);
      ok = true;
      return { loseWorker, late, healthMs, recovered: next.epoch };
    }
    let stopSettled = false;
    const stop = fetch(api + "/api/services/demo/stop", {
      method: "POST",
      headers: { ...headers, "content-type": "application/json" },
      body: '{"confirm":true}',
      signal: AbortSignal.timeout(natural ? 22000 : 10000),
    })
      .then(
        (r) => r.status,
        () => null,
      )
      .finally(() => {
        stopSettled = true;
      });
    await pause(150);
    assert.equal(stopSettled, false, "stop overtook pending launch");
    if (natural) {
      let laterSettled = false;
      const later = fetch(api + "/api/health", {
        signal: AbortSignal.timeout(natural ? 22000 : 10000),
      })
        .then((r) => r.status)
        .finally(() => {
          laterSettled = true;
        });
      await pause(250);
      assert.equal(laterSettled, false, "read overtook queued stop");
      assert.equal(await pending, 409);
      assert.equal(await stop, 200);
      assert.equal(await later, 200);
      await vacant(port);
      child.stdin.end();
      assert.deepEqual(await bounded(closed, 10000, null), [0, null]);
      ok = true;
      return { natural, healthMs, ordered: true };
    }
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
    assert.notEqual(await stop, 200, "queued mutation ran during shutdown");
    await vacant(port);
    const reopened = fixture(tool("gateway"), args, env);
    try {
      const res = await fetch((await reopened.ready) + "/api/services", {
        headers,
        signal: AbortSignal.timeout(natural ? 22000 : 10000),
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
    return { terminate, retrying, late, healthMs, ms: Math.ceil(ms) };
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
cases.push(await trial(false, false, true));
cases.push(await trial(false, false, false, true));
cases.push(await trial(false,false,false,false,"success"));
cases.push(await trial(false,false,false,false,"shutdown"));
cases.push(await trial(false,false,true,false,"worker-loss"));
console.log(JSON.stringify({ cases, clean: true }));
