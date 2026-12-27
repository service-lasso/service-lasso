// Compare only disposable loopback services and a generated native owner.
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { createSocket } from "node:dgram";
import { once } from "node:events";
import { mkdir, mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { createInterface } from "node:readline";
import { waitForServiceReadiness } from "../../../dist/runtime/health/waitForReadiness.js";

const binary = resolve(process.argv[2]);
const tool = (name) =>
  join(dirname(binary), name + (process.platform === "win32" ? ".exe" : ""));
const host = "127.0.0.1",
  passed = [];
for (const [mode, required, attempts, ready] of [
  ["match", true, 1, true],
  ["wrong", true, 2, false],
  ["silent", true, 2, false],
  ["retry", true, 2, true],
  ["long", true, 2, false],
  ["wrong", false, 1, true],
]) {
  const root = await mkdtemp(join(tmpdir(), "owned-udp-"));
  const workspace = join(root, "work"),
    catalog = join(root, "catalog"),
    serviceRoot = join(catalog, "demo");
  await mkdir(serviceRoot, { recursive: true });
  execFileSync(tool("state-fixture"), [workspace, "create"], {
    timeout: 10000,
  });
  const peer = createSocket("udp4");
  peer.bind(0, host);
  await once(peer, "listening");
  const { port } = peer.address();
  const check = {
    type: "udp",
    ...(mode === "match" ? { address: host + ":" + port } : { host, port }),
    required,
    send: "ping",
    expect: mode === "long" ? "x".repeat(1024) : "pong",
    interval: 60,
    timeout: 150,
    retries: 2,
    start_period: 350,
  };
  const manifest = {
    id: "demo",
    name: "Demo",
    executable: tool("lasso-process-fixture"),
    args: ["udp-health", String(port), mode],
    ports: { service: port },
    healthchecks: [check],
  };
  const manifestPath = join(serviceRoot, "service.json");
  await writeFile(manifestPath, JSON.stringify(manifest));
  let count = 0,
    reference;
  peer.on("message", (packet, client) => {
    assert.equal(packet.toString(), "ping");
    count++;
    if (mode !== "silent")
      peer.send(
        mode === "long"
          ? "x".repeat(1025)
          : mode === "wrong" || (mode === "retry" && count === 1)
            ? "no"
            : "pong",
        client.port,
        client.address,
      );
  });
  try {
    reference = await waitForServiceReadiness({
      manifest,
      serviceRoot,
      manifestPath,
    });
    assert.equal(reference.attempts, attempts);
    assert.equal(reference.ready, ready);
  } finally {
    peer.close();
    await once(peer, "close");
  }
  const child = spawn(
    binary,
    ["supervise", workspace, catalog, tool("lasso-process-custodian")],
    { env: { PATH: "" }, stdio: ["pipe", "pipe", "inherit"] },
  );
  const exit = once(child, "exit"),
    lines = createInterface({ input: child.stdout });
  const receive = async () =>
    JSON.parse(
      (await once(lines, "line", { signal: AbortSignal.timeout(8000) }))[0],
    );
  const timer = setTimeout(() => child.kill("SIGKILL"), 15000);
  try {
    const { generation } = await receive();
    const answer = receive();
    child.stdin.write(
      JSON.stringify({ action: "start", generation, serviceId: "demo" }) + "\n",
    );
    const result = await answer;
    assert.equal(result.ok, reference.ready, mode);
    if (result.ok) assert.equal(result.result.healthy, true);
    else assert.match(result.error, /required health check failed/);
  } finally {
    child.stdin.end();
    const [code] = await exit;
    clearTimeout(timer);
    lines.close();
    assert.equal(code, 0);
  }
  const released = createSocket("udp4");
  released.bind(port, host);
  await once(released, "listening");
  released.close();
  await once(released, "close");
  await rm(root, { recursive: true, force: true });
  passed.push({ mode, required, attempts, ready });
}
console.log(JSON.stringify({ ok: true, passed, qualified: false }));
