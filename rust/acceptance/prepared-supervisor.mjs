// Private Linux supervisor trial. No installed default or production workspace.
import { spawn, spawnSync } from "node:child_process";
import { randomBytes } from "node:crypto";
import {
  mkdtemp,
  mkdir,
  writeFile,
  rm,
  rename,
  lstat,
  readdir,
  link,
} from "node:fs/promises";
import { createServer } from "node:net";
import { once } from "node:events";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import assert from "node:assert/strict";
import { fixture } from "./http-fixtures.mjs";

const bin = resolve(process.argv[2]),
  tool = (name) => join(bin, "lasso-" + name);
const root = await mkdtemp(join(tmpdir(), "prepared-supervisor-"));
// Keep every Broker endpoint inside a short fresh test-only directory.
const sockets = await mkdtemp("/tmp/sl-prepared-");
const work = join(root, "workspace"),
  services = join(root, "services");
const args = [work, services, tool("process-custodian"), tool("api")];
const flag = "--prepared-checkout";
const admin = randomBytes(32).toString("hex");
const env = {
  PATH: "",
  TMPDIR: sockets,
  SERVICE_LASSO_API_TOKEN: admin,
  LASSO_OBSERVER_TOKEN: randomBytes(32).toString("hex"),
  LASSO_BROKER_WORKSPACE: "1",
  LASSO_OWNED_BROKER_CATALOG: resolve("services"),
  LASSO_OWNED_BROKER_CACHE: join(root, "cache"),
};
async function reject(reason, extra = [], change = {}) {
  const child = spawn(tool("gateway"), [...args, flag, ...extra], {
    env: { ...env, ...change },
    timeout: 60000,
    killSignal: "SIGKILL",
  });
  let output = "";
  child.stdout.on("data", (b) => {
    output += b;
  });
  let err = "";
  child.stderr.on("data", (b) => {
    err += b;
  });
  const [code, signal] = await once(child, "close");
  assert.equal(signal, null);
  assert.equal(code, 1);
  assert.equal(output, "");
  assert.match(err, reason);
}
async function session(prepared, run, crash = false) {
  let interrupted = false;
  const child = fixture(
    tool("gateway"),
    prepared ? [...args, flag] : args,
    env,
    { startupMs: 60000 },
  );
  try {
    const api = await child.ready;
    await run(async (path, body, status = 200, auth = true) => {
      const res = await fetch(api + "/api/" + path, {
        method: body ? "POST" : "GET",
        headers: {
          ...(body ? { "content-type": "application/json" } : {}),
          ...(auth ? { authorization: "Bearer " + admin } : {}),
        },
        body: JSON.stringify(body),
        signal: AbortSignal.timeout(120000),
      });
      assert.equal(res.status, status, path);
      return res.json();
    });
    if (crash) {
      // Keep a hard link to the exact generated socket while the owner is
      // alive. #2585 tracks production recovery separately. This fixture
      // never removes or replaces an endpoint supplied by another workspace.
      const names = await readdir(sockets);
      assert.equal(names.length, 1);
      assert.match(
        names[0],
        /^service-lasso-secretsbroker-slw_[a-f0-9]{24}\.sock$/,
      );
      const endpoint = join(sockets, names[0]);
      const held = await lstat(endpoint, { bigint: true });
      assert.ok(held.isSocket());
      const witness = join(sockets, "witness");
      await link(endpoint, witness);
      interrupted = await child.interruptOwner();
      assert.equal(interrupted, true);
      // Quarantine only the test fixture's witnessed remnant. No production recovery credit.
      const stale = await lstat(endpoint, { bigint: true }).catch((e) => {
        if (e.code !== "ENOENT") throw e;
        return null;
      });
      if (stale) {
        assert.equal(stale.dev, held.dev);
        assert.equal(stale.ino, held.ino);
        await rename(endpoint, join(sockets, "quarantine"));
      }
    }
  } finally {
    if (!interrupted)
      assert.equal(await child.close(), true, "confirmed supervisor shutdown");
  }
}
const occupied = createServer((socket) => socket.destroy());
occupied.listen(0, "127.0.0.1");
await once(occupied, "listening");
const port = occupied.address().port;
async function freePort(port) {
  const check = createServer();
  check.listen(port, "127.0.0.1");
  await once(check, "listening");
  const assigned = check.address().port;
  check.close();
  await once(check, "close");
  return assigned;
}
const dependencyPort = await freePort(0);
const active = ["@nginx", "echo-service"];
const all = [
  "@archive",
  "@java",
  "@localcert",
  "@nginx",
  "@traefik",
  "@node",
  "@python",
  "@secretsbroker",
  "echo-service",
  "@serviceadmin",
  "@tui",
  "@cli",
];
async function state(call, running) {
  const inventory = await call("services");
  assert.equal(inventory.services.length, all.length);
  for (const id of active) {
    const status = inventory.services.find((s) => s.id === id).lifecycle;
    assert.equal(status.configured, true, id);
    assert.equal(status.running, running, id);
  }
  if (running)
    for (const p of [dependencyPort, port])
      await assert.rejects(freePort(p), { code: "EADDRINUSE" });
}
try {
  assert.equal(
    spawnSync(tool("gateway"), ["--prepare-broker-workspace", work], {
      env: { PATH: "" },
      timeout: 15000,
    }).status,
    0,
  );
  for (const id of all) {
    const dir = join(services, id);
    await mkdir(dir, { recursive: true });
    const m = { id, name: id, enabled: active.includes(id) };

    if (id === "echo-service") m.depend_on = ["@nginx"];
    if (m.enabled)
      Object.assign(m, {
        executable: tool("process-fixture"),
        ports: { service: id === "echo-service" ? port : dependencyPort },
        args: ["tree", "127.0.0.1:${SERVICE_PORT}"],
        healthchecks: [{ type: "tcp", port: "${SERVICE_PORT}" }],
      });
    await writeFile(join(dir, "service.json"), JSON.stringify(m));
  }
  await reject(/requires acknowledged setup/);
  await session(false, async (call) => {
    await call("setup/bootstrap", {}, 201, false);
  });
  await reject(/requires acknowledged setup/);
  await session(false, async (call) => {
    await call("runtime/auth/first-run", undefined, 200, false);
    await call("runtime/auth/first-run/acknowledge", {}, 200, false);
  });
  await reject(/unprepared checkout/);
  await session(false, async (call) => {
    for (const id of active)
      await call("services/" + id + "/config", { confirm: true });
    await state(call, false);
  });
  await reject(/os error 98/);
  await freePort(dependencyPort);
  await session(false, (call) => state(call, false));
  occupied.close();
  await once(occupied, "close");
  await reject(/unsupported prepared checkout profile/, ["--validate-launch"]);
  await reject(/unsupported prepared checkout profile/, [], {
    LASSO_NATIVE_BINDING_PIPE: "1",
  });
  await session(true, (call) => state(call, true));
  await session(false, (call) => state(call, false));
  await freePort(dependencyPort);
  await freePort(port);
  // A previous boot committed desired owners but died before clean shutdown.
  // Prepared entry must refuse before ordinary recovery can recreate an input.
  await session(true, (call) => state(call, true), true);
  const serviceRoot = join(
    work,
    ".service-lasso/native-state/services/run/echo-service",
  );
  const generations = (await readdir(serviceRoot)).filter((name) =>
    /^[a-f0-9]{64}$/.test(name),
  );
  assert.equal(generations.length, 1);
  const dir = join(serviceRoot, generations[0], "data");
  const moved = join(root, "held-configuration");
  await rename(dir, moved);
  await reject(/prepared checkout requires settled recovery/);
  await assert.rejects(lstat(dir), { code: "ENOENT" });
  await freePort(dependencyPort);
  await freePort(port);
  await rename(moved, dir);
  await reject(/prepared checkout requires settled recovery/);
  await session(false, (call) => state(call, true));
  await freePort(dependencyPort);
  await freePort(port);
  await rename(dir, moved);
  await reject(/prepared checkout inputs unavailable/);
  await assert.rejects(lstat(dir), { code: "ENOENT" });
  await freePort(dependencyPort);
  await freePort(port);
  await rename(moved, dir);
  await session(true, (call) => state(call, true));
  await freePort(dependencyPort);
  await freePort(port);
  await rm(sockets, { recursive: true });
  await rm(root, { recursive: true });
  console.log(
    JSON.stringify({
      prepared: true,
      automaticBrokerRecovery: false,
      recoveryRefused: true,
      missingRefused: true,
      rollback: true,
      clean: true,
    }),
  );
} catch (error) {
  console.error("Retained generated supervisor trial", root, sockets);
  throw error;
} finally {
  if (occupied.listening) occupied.close();
}
