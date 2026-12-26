// Real gateway, finite loopback connections only. No live endpoint input.
import assert from "node:assert/strict";
import { randomBytes } from "node:crypto";
import { once } from "node:events";
import { mkdir, mkdtemp, rm, writeFile } from "node:fs/promises";
import { createConnection } from "node:net";
import { tmpdir } from "node:os";
import { join, isAbsolute } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { fixture } from "./http-fixtures.mjs";
const bin = process.argv[2];
assert.ok(isAbsolute(bin));
const root = await mkdtemp(join(tmpdir(), "sl-connections-"));
const workspace = join(root, "workspace"),
  catalog = join(root, "services");
const key = () => randomBytes(32).toString("hex");
const sockets = [];
let gateway,
  ok = false;
try {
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
    { PATH: "", SERVICE_LASSO_API_TOKEN: key(), LASSO_OBSERVER_TOKEN: key() },
  );
  const url = new URL(await gateway.ready);
  const connect = async () => {
    const socket = createConnection({
      host: url.hostname,
      port: Number(url.port),
    });
    sockets.push(socket);
    socket.on("error", () => {});
    await once(socket, "connect", { signal: AbortSignal.timeout(5000) });
    return socket;
  };
  const request = "GET /api/health HTTP/1.1\r\nHost: " + url.host + "\r\n\r\n";
  async function admitted() {
    const socket = await connect();
    // Require a real response first. TCP establishment alone includes backlog entries.
    const header = new Promise((resolve, reject) => {
      let text = "";
      const onData = (b) => {
        text += b.toString("ascii");
        if (text.length > 8192) reject(new Error("oversize health reply"));
        if (text.includes("\r\n\r\n")) {
          socket.off("data", onData);
          resolve(text.startsWith("HTTP/1.1 200 "));
        }
      };
      socket.on("data", onData);
      socket.once("close", () => reject(new Error("closed before reply")));
    });
    socket.write(request);
    assert.equal(
      await Promise.race([header, delay(5000, false, { ref: false })]),
      true,
    );
    socket.write("GET /api/health HTTP/1.1\r\nHost: ");
  }
  for (let batch = 0; batch < 8; batch++)
    await Promise.all(Array.from({ length: 16 }, admitted));
  assert.ok(sockets.every((s) => !s.destroyed));
  const pending = await connect();
  const response = once(pending, "data", { signal: AbortSignal.timeout(5000) });
  const first = response.then(() => true);
  first.catch(() => {});
  pending.write(request);
  assert.equal(await Promise.race([first, delay(180, false)]), false);
  sockets[0].destroy();
  const [bytes] = await response;
  assert.match(bytes.toString("ascii"), /^HTTP\/1.1 200 /);
  for (const s of sockets.slice(1, 65)) s.destroy();
  const recovered = await fetch(url.origin + "/api/health", {
    headers: { connection: "close" },
    signal: AbortSignal.timeout(5000),
  });
  assert.equal(recovered.status, 200);
  assert.equal((await recovered.json()).status, "ok");
  ok = true;
} finally {
  const closed = !gateway || (await gateway.close());
  for (const s of sockets) s.destroy();
  if (ok && closed) await rm(root, { recursive: true, force: true });
  else console.error("Retained capacity fixture", root);
  assert.ok(closed);
}
console.log(
  JSON.stringify({
    ok: true,
    trial: process.argv[3],
    held: 128,
    resumed: 1,
    shutdownWithPartialRequests: true,
  }),
);
