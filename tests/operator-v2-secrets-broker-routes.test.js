import test from "node:test";
import assert from "node:assert/strict";
import { createServer } from "node:http";
import { once } from "node:events";
import { mkdir, rm } from "node:fs/promises";
import path from "node:path";
import { startApiServer } from "../dist/server/index.js";
import {
  resolveSecretsBrokerDataPaths,
  writeSecretsBrokerOperatorConfig,
} from "../dist/runtime/broker/operator-config.js";
import { makeTempServicesRoot, writeManifest } from "./test-helpers.js";

test("v2 Broker GET uses real legacy management HTTP and pages closed rows; failures stay private", async () => {
  const roots = await makeTempServicesRoot("v2-broker-inventory-");
  const registries = {
    SERVICE_LASSO_INSTANCE_REGISTRY_PATH: path.join(roots.tempRoot, "instances.json"),
    SERVICE_LASSO_HOST_PORT_REGISTRY_PATH: path.join(roots.tempRoot, "ports.json"),
  };
  const previous = Object.fromEntries(Object.keys(registries).map((key) => [key, process.env[key]]));
  Object.assign(process.env, registries);
  let mode = "ready";
  const requests = [];
  const broker = createServer((request, response) => {
    if (request.url !== "/v1/management/secrets") {
      response.writeHead(404);
      response.end("{}");
      return;
    }
    requests.push({
      method: request.method,
      authenticated: request.headers.authorization === "Bearer synthetic-inventory-test-token",
    });
    response.writeHead(mode === "ready" ? 200 : 503, { "content-type": "application/json" });
    response.end(
      JSON.stringify(
        mode === "ready"
          ? {
              outcome: "ready",
              results: ["alpha", "beta"].map((name) => ({
                ref: `service/example/example.${name}`,
                sourceId: name === "alpha" ? "broker-generated:@example" : "management:edit",
                state: "present",
                value: "PRIVATE_VALUE_SENTINEL",
                metadata: { refHash: "PRIVATE_HASH_SENTINEL", prefix: "PRIVATE_PREFIX_SENTINEL" },
              })),
            }
          : { error: "PRIVATE_FAILURE_SENTINEL" },
      ),
    );
  });
  broker.listen(0, "127.0.0.1");
  await once(broker, "listening");
  let runtime;
  try {
    const serviceRoot = await writeManifest(roots.servicesRoot, "@secretsbroker", {
      id: "@secretsbroker",
      name: "Fixture Broker",
      description: "Inventory route fixture",
      executable: process.execPath,
      ports: { service: broker.address().port },
      healthcheck: { type: "process" },
    });
    await writeManifest(roots.servicesRoot, "inventory-consumer", {
      id: "inventory-consumer",
      name: "Inventory Consumer",
      description: "Broker consumer fixture",
      broker: { imports: [{ namespace: "service/example", ref: "example.alpha", as: "ALPHA" }] },
    });
    const paths = resolveSecretsBrokerDataPaths(serviceRoot);
    await mkdir(paths.brokerStateDir, { recursive: true });
    await writeSecretsBrokerOperatorConfig(serviceRoot, {
      version: 1,
      storePath: paths.storePath,
      auditPath: paths.auditPath,
      masterKeyFile: paths.masterKeyFile,
      apiToken: "synthetic-inventory-test-token",
      initializedAt: new Date().toISOString(),
    });
    runtime = await startApiServer({ port: 0, ...roots, autostart: false });
    const read = async (query) => {
      const response = await fetch(`${runtime.url}/api/operator/v2/secrets-broker${query}`);
      const text = await response.text();
      assert.doesNotMatch(text, /PRIVATE_|synthetic-inventory-test-token|masterKeyFile|storePath/);
      return { status: response.status, body: JSON.parse(text) };
    };
    const first = await read("?limit=1");
    assert.equal(first.status, 200);
    assert.equal(first.body.data.rows.length, 1);
    assert.ok(first.body.data.nextCursor);
    assert.equal(first.body.data.rows[0].provider, "broker-generated:@example");
    assert.deepEqual(first.body.data.rows[0].serviceIds, ["inventory-consumer"]);
    const second = await read(`?limit=1&cursor=${encodeURIComponent(first.body.data.nextCursor)}`);
    assert.equal(second.status, 200);
    assert.notEqual(second.body.data.rows[0].ref, first.body.data.rows[0].ref);
    assert.equal(second.body.data.nextCursor, null);
    assert.equal(second.body.data.rows[0].provider, "management:edit");
    assert.deepEqual(Object.keys(first.body.data.rows[0]).sort(), [
      "namespace",
      "provider",
      "ref",
      "rowId",
      "serviceIds",
      "status",
    ]);
    assert.ok(
      requests.length >= 2 && requests.every((request) => request.method === "GET" && request.authenticated),
    );
    mode = "failed";
    assert.equal((await read("")).status, 503);
    const write = await fetch(`${runtime.url}/api/operator/v2/secrets-broker`, { method: "POST" });
    assert.ok([404, 405].includes(write.status));
  } finally {
    if (runtime) await runtime.stop();
    await new Promise((resolve) => broker.close(resolve));
    for (const [key, value] of Object.entries(previous)) {
      if (value === undefined) delete process.env[key];
      else process.env[key] = value;
    }
    await rm(roots.tempRoot, { recursive: true, force: true });
  }
});
