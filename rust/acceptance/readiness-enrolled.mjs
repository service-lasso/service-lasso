// Disposable credentials, catalog Broker, service, gateway and worker only.
import assert from "node:assert/strict";
import { once } from "node:events";
import { unlink, mkdir, readFile, rename, writeFile } from "node:fs/promises";
import { createServer } from "node:net";
import { join } from "node:path";
import { setTimeout as pause } from "node:timers/promises";
import { runSetupAcceptance } from "./setup.mjs";

const held = process.argv[3] === "--held-worker";
const bin = process.argv[2];
let marker,
  healthMs,
  restarted = false,
  phase = "catalog";
const result = await runSetupAcceptance(bin, {
  heldHealthWorker: held,
  async onCatalog({ catalog, root }) {
    marker = join(root, "..", "probe-received");
    const listener = createServer();
    listener.listen(0, "127.0.0.1");
    await once(listener, "listening");
    const port = listener.address().port;
    listener.close();
    await once(listener, "close");
    const service = join(catalog, "delayed");
    await mkdir(service);
    await writeFile(
      join(service, "service.json"),
      JSON.stringify({
        id: "delayed",
        name: "Delayed",
        executable: join(bin, "lasso-process-fixture"),
        args: ["stall-http", String(port), marker],
        ports: { service: port },
        healthchecks: [
          {
            type: "http",
            url: "http://127.0.0.1:${SERVICE_PORT}/health",
            start_period: 350,
            timeout: 4000,
            retries: 1,
          },
        ],
      }),
    );
    phase = "enrollment";
  },
  async onInitialized({ api, admin, root }) {
    phase = "start";
    let settled = false;
    const pending = fetch(api + "/api/services/delayed/start", {
      method: "POST",
      headers: {
        "content-type": "application/json",
        authorization: "Bearer " + admin,
      },
      body: JSON.stringify({ confirm: true }),
      signal: AbortSignal.timeout(12000),
    })
      .then(
        (r) => r.status,
        () => null,
      )
      .finally(() => {
        settled = true;
      });
    const until = performance.now() + 6000;
    while (
      !settled &&
      performance.now() < until &&
      !(await readFile(marker, "utf8").catch(() => null))
    )
      await pause(20);
    assert.equal(await readFile(marker, "utf8"), "requested");
    phase = "health";
    const begin = performance.now();
    const health = await fetch(api + "/api/health", {
      signal: AbortSignal.timeout(1500),
    });
    assert.equal(health.status, 200);
    assert.equal((await health.json()).api.status, "up");
    healthMs = Math.ceil(performance.now() - begin);
    assert.equal(settled, false);
    phase = "lost enrollment";
    const credentials = join(
      root,
      ".service-lasso",
      "secretsbroker",
      "runtime-credentials.json",
    );
    const retained = join(root, "held-enrollment");
    let crossing;
    if (held) {
      phase = "worker waiting";
      await writeFile(join(root, "..", "health.armed"), "", { flag: "wx" });
      crossing = fetch(api + "/api/health", {
        signal: AbortSignal.timeout(1500),
      }).catch(() => null);
      const deadline = performance.now() + 1000;
      while (
        !(await readFile(join(root, "..", "health.waiting")).catch(() => null))
      ) {
        assert.ok(performance.now() < deadline);
        await pause(2);
      }
    }
    await rename(credentials, retained);
    try {
      if (held) {
        phase = "withdrawn during exchange";
        await unlink(join(root, "..", "health.armed"));
        const answer = await crossing;
        assert.equal(answer?.status, 403);
        assert.deepEqual(await answer.json(), { error: "setup_required" });
      }
      const denied = await fetch(api + "/api/health", {
        signal: AbortSignal.timeout(1000),
      });
      assert.equal(denied.status, 403);
      assert.deepEqual(await denied.json(), { error: "setup_required" });
      assert.equal(settled, false);
    } finally {
      await rename(retained, credentials);
    }
    phase = "revalidated";
    const restored = await fetch(api + "/api/health", {
      signal: AbortSignal.timeout(1000),
    });
    assert.equal(restored.status, 200);
    assert.equal(settled, false);
    phase = "rollback";
    assert.equal(await pending, 409);
    phase = "restart";
  },
  async onRestart({ api, admin }) {
    const response = await fetch(api + "/api/services", {
      headers: { authorization: "Bearer " + admin },
      signal: AbortSignal.timeout(3000),
    });
    assert.equal(response.status, 200);
    const row = (await response.json()).services.find(
      (s) => s.id === "delayed",
    );
    assert.equal(row.lifecycle.running, false);
    restarted = true;
  },
});
assert.ok(
  result.ok && restarted && Number.isFinite(healthMs),
  "enrolled readiness failed at " +
    phase +
    " " +
    JSON.stringify(result.failures),
);
console.log(
  JSON.stringify({
    ok: true,
    healthMs,
    held,
    revalidated: true,
    restarted,
    qualified: false,
  }),
);
