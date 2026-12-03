import test from "node:test";
import assert from "node:assert/strict";
import { rm } from "node:fs/promises";
import { startApiServer } from "../dist/server/index.js";
import { resetLifecycleState } from "../dist/runtime/lifecycle/store.js";
import { makeTempServicesRoot, writeManifest, ensureTestSecretsBrokerReady } from "./test-helpers.js";

// node-sample-service declares required broker refs (sample.GENERATED_TOKEN). Start
// refuses it with "required broker refs are unresolved (...:degraded)" when no
// Secrets Broker is running, so lifecycle availability must not advertise start.
function brokerBackedManifest(serviceId, required) {
  return {
    id: serviceId, name: "Broker-backed fixture", description: "Requires broker refs at start", version: "1.0.0",
    executable: process.execPath, args: ["-e", "setInterval(() => {}, 1000)"],
    healthcheck: { type: "process" },
    broker: {
      enabled: true,
      namespace: `services/${serviceId}`,
      imports: [{ namespace: `services/${serviceId}`, ref: "fixture.TOKEN", as: "FIXTURE_TOKEN", required }],
    },
  };
}

test("start availability is dependency_blocked when required broker refs have no running Secrets Broker", async () => {
  resetLifecycleState();
  const { tempRoot, servicesRoot, workspaceRoot } = await makeTempServicesRoot("core-broker-readiness-");
  await writeManifest(servicesRoot, "broker-required-fixture", brokerBackedManifest("broker-required-fixture", true));
  await writeManifest(servicesRoot, "broker-optional-fixture", brokerBackedManifest("broker-optional-fixture", false));
  await ensureTestSecretsBrokerReady(workspaceRoot);
  const server = await startApiServer({ port: 0, servicesRoot, workspaceRoot });
  try {
    const availability = async (serviceId) => {
      const body = await (await fetch(`${server.url}/api/operator/v2/services/${serviceId}/lifecycle-availability`)).json();
      return body.data.capabilities.find((capability) => capability.id === "service_start").availability;
    };
    const required = await availability("broker-required-fixture");
    assert.equal(required.available, false);
    assert.equal(required.reasonCode, "dependency_blocked");
    const optional = await availability("broker-optional-fixture");
    assert.notEqual(optional.reasonCode, "dependency_blocked", "optional broker refs do not block start");
  } finally {
    await server.stop().catch(() => undefined);
    resetLifecycleState();
    await rm(tempRoot, { recursive: true, force: true });
  }
});
