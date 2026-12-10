import assert from "node:assert/strict";
import { readFile, rm, writeFile } from "node:fs/promises";
import path from "node:path";
import test from "node:test";
import { startApiServer } from "../dist/server/index.js";
import { makeTempServicesRoot } from "./test-helpers.js";

test("AC-P192-3 HTTP pages the real instance registry and restricts it to local operators", async (t) => {
  const { tempRoot, servicesRoot, workspaceRoot } = await makeTempServicesRoot("v2-instances-");
  const registryPath = path.join(tempRoot, "instances.json");
  const registryPaths = {
    SERVICE_LASSO_INSTANCE_REGISTRY_PATH: registryPath,
    SERVICE_LASSO_HOST_PORT_REGISTRY_PATH: path.join(tempRoot, "ports.json"),
  };
  const previous = Object.fromEntries(Object.keys(registryPaths).map((key) => [key, process.env[key]]));
  Object.assign(process.env, registryPaths);
  let runtime;
  t.after(async () => {
    try {
      await runtime?.stop();
    } finally {
      for (const [key, value] of Object.entries(previous)) {
        if (value === undefined) delete process.env[key];
        else process.env[key] = value;
      }
      await rm(tempRoot, { recursive: true, force: true });
    }
  });
  runtime = await startApiServer({ port: 0, servicesRoot, workspaceRoot, autostart: false });
  const registry = JSON.parse(await readFile(registryPath, "utf8"));
  const registered = registry.instances[0];
  const historical = {
    ...registered,
    instanceId: "sl_ffffffffffffffff",
    phase: "stopped",
    apiUrl: "http://127.external.example:80/private",
    apiPort: 80,
    privateFixture: "PRIVATE_INSTANCE_FIXTURE",
  };
  registry.instances.push(historical);
  await writeFile(registryPath, JSON.stringify(registry));

  const url = `${runtime.url}/api/operator/v2/instances`;
  const first = await fetch(url + "?limit=1");
  assert.equal(first.status, 200);
  assert.equal(first.headers.get("cache-control"), "no-store");
  const page = (await first.json()).data;
  assert.deepEqual(page.rows, [
    {
      id: registered.instanceId,
      name: `Service Lasso (${registered.instanceId})`,
      baseUrl: runtime.url,
      status: "active",
      lastSeen: registered.heartbeatAt,
    },
  ]);
  assert.ok(page.nextCursor);
  const second = await fetch(url + "?limit=1&cursor=" + encodeURIComponent(page.nextCursor));
  assert.equal(second.status, 200);
  const continuation = (await second.json()).data;
  assert.equal(continuation.snapshotId, page.snapshotId);
  assert.deepEqual(continuation.rows, [
    {
      id: historical.instanceId,
      name: `Service Lasso (${historical.instanceId})`,
      status: "stale",
      baseUrl: null,
      lastSeen: historical.heartbeatAt,
    },
  ]);
  assert.equal(continuation.nextCursor, null);
  for (const query of ["?limit=0", "?limit=1&limit=2", "?unknown=1", "?cursor=invalid"]) {
    assert.equal((await fetch(url + query)).status, 400);
  }
  const remote = await fetch(url, {
    headers: {
      "x-service-lasso-internal-proxy": "serviceadmin",
      "x-service-lasso-proxy": "serviceadmin",
      "x-service-lasso-trusted-ingress": "serviceadmin-loopback",
      "x-service-lasso-client-address": "192.0.2.44",
      "x-service-lasso-zitadel-user-id": "fixture-reader",
      "x-service-lasso-zitadel-roles": "viewer",
    },
  });
  assert.equal(remote.status, 403);
  assert.equal((await fetch(url, { headers: { origin: "https://external.example" } })).status, 403);
});
