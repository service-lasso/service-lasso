import test from "node:test";
import assert from "node:assert/strict";
import path from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { catalogFixture } from "./helpers/operator-v2-catalog-fixture.mjs";
import { startApiServer } from "../dist/server/index.js";

async function call(runtime, suffix, body) {
  const response = await fetch(`${runtime.url}/api/operator/v2/${suffix}`, {
    ...(body === undefined ? {} : { method: "POST", body: JSON.stringify(body) }),
    headers: { "content-type": "application/json" },
  });
  const text = await response.text();
  assert.doesNotMatch(text, /PRIVATE_CANARY|downloadUrl|targetPath|workspaceRoot|servicesRoot/);
  const envelope = JSON.parse(text);
  assert.equal(envelope.contractVersion, "service-lasso-operator.v2", text);
  return { status: response.status, data: envelope.data, error: envelope.error };
}
const executeBody = (preview) => {
  // Clients reject a confirmation that outlives its plan.
  assert.ok(Date.parse(preview.confirmation.expiresAt) <= Date.parse(preview.expiresAt));
  return {
  planId: preview.planId,
  expectedRevision: preview.expectedRevision,
  idempotencyKey: "catalog-route-install-0001",
  confirmationId: preview.confirmation.id,
  confirmationResponse: preview.confirmation.phraseKey,
  };
};
test("AC-P192-2/4 real HTTP catalog confirmation, durable operation and installed readback", async () => {
  const fixture = await catalogFixture();
  let runtime;
  const previous = {};
  for (const [key, name] of [
    ["SERVICE_LASSO_INSTANCE_REGISTRY_PATH", "instances.json"],
    ["SERVICE_LASSO_HOST_PORT_REGISTRY_PATH", "ports.json"],
  ]) {
    previous[key] = process.env[key];
    process.env[key] = path.join(fixture.root, name);
  }
  try {
    const { context } = fixture;
    runtime = await startApiServer({
      port: 0,
      servicesRoot: context.servicesRoot,
      workspaceRoot: context.workspaceRoot,
      serviceCatalogUrl: context.catalogUrl,
      serviceCatalogGithubApiBaseUrl: context.githubApiBaseUrl,
      runtimeGenerationId: context.generation,
      autostart: false,
    });
    const listing = await call(runtime, "catalog");
    assert.equal(listing.status, 200);
    const available = await call(runtime, "catalog/different-package/install/availability");
    assert.equal(available.status, 200, JSON.stringify(available));
    const preview = await call(runtime, "catalog/different-package/install/preview", {
      expectedRevision: available.data.expectedRevision,
    });
    assert.equal(preview.status, 200, JSON.stringify(preview));
    const body = executeBody(preview.data);
    const wrong = await call(runtime, "catalog/different-package/install/execute", {
      ...body,
      confirmationResponse: "wrong phrase",
    });
    assert.equal(wrong.status, 409);
    assert.equal(wrong.error.code, "confirmation_required");
    const accepted = await call(runtime, "catalog/different-package/install/execute", body);
    assert.equal(accepted.status, 200, JSON.stringify(accepted));
    let operation;
    for (let count = 0; count < 100; count++) {
      const read = await call(runtime, `operations/${accepted.data.operation.operationId}`);
      assert.equal(read.status, 200, JSON.stringify(read));
      operation = read.data.operation;
      if (["succeeded", "failed", "skipped", "unknown_after_crash"].includes(operation.status)) break;
      await delay(50);
    }
    assert.equal(operation.status, "succeeded", JSON.stringify(operation));
    const installed = await call(runtime, "installed");
    assert.equal(installed.status, 200);
    assert.match(JSON.stringify(installed.data), /catalog-service/);
    const reconciled = await call(runtime, "catalog");
    assert.match(JSON.stringify(reconciled.data), /"installed":true/);
    const replay = await call(runtime, "catalog/different-package/install/execute", body);
    assert.equal(replay.status, 200);
    assert.equal(replay.data.operation.operationId, accepted.data.operation.operationId);
    const noOverwrite = await call(runtime, "catalog/different-package/install/availability");
    assert.equal(noOverwrite.data.availability.available, false);
  } finally {
    await runtime?.stop();
    await fixture.close();
    for (const [key, value] of Object.entries(previous)) {
      if (value === undefined) delete process.env[key];
      else process.env[key] = value;
    }
  }
});

test("AC-P192-2 real HTTP refuses missing confirmation and changed archive bytes", async () => {
  const fixture = await catalogFixture();
  let runtime;
  const previous = {};
  for (const [key, name] of [
    ["SERVICE_LASSO_INSTANCE_REGISTRY_PATH", "instances.json"],
    ["SERVICE_LASSO_HOST_PORT_REGISTRY_PATH", "ports.json"],
  ]) {
    previous[key] = process.env[key];
    process.env[key] = path.join(fixture.root, name);
  }
  try {
    const { context } = fixture;
    runtime = await startApiServer({
      port: 0,
      servicesRoot: context.servicesRoot,
      workspaceRoot: context.workspaceRoot,
      serviceCatalogUrl: context.catalogUrl,
      serviceCatalogGithubApiBaseUrl: context.githubApiBaseUrl,
      runtimeGenerationId: context.generation,
      autostart: false,
    });
    const available = await call(runtime, "catalog/different-package/install/availability");
    assert.equal(available.status, 200, JSON.stringify(available));
    const preview = await call(runtime, "catalog/different-package/install/preview", {
      expectedRevision: available.data.expectedRevision,
    });
    assert.equal(preview.status, 200, JSON.stringify(preview));
    const body = executeBody(preview.data);
    const missing = { ...body };
    delete missing.confirmationId;
    assert.equal((await call(runtime, "catalog/different-package/install/execute", missing)).status, 400);
    fixture.mutate();
    const accepted = await call(runtime, "catalog/different-package/install/execute", body);
    assert.equal(accepted.status, 200, JSON.stringify(accepted));
    let operation;
    for (let count = 0; count < 100; count++) {
      const read = await call(runtime, `operations/${accepted.data.operation.operationId}`);
      operation = read.data.operation;
      if (["succeeded", "failed", "skipped", "unknown_after_crash"].includes(operation.status)) break;
      await delay(50);
    }
    assert.equal(operation.status, "failed");
    const installed = await call(runtime, "installed");
    assert.doesNotMatch(JSON.stringify(installed.data), /catalog-service/);
  } finally {
    await runtime?.stop();
    await fixture.close();
    for (const [key, value] of Object.entries(previous)) {
      if (value === undefined) delete process.env[key];
      else process.env[key] = value;
    }
  }
});
