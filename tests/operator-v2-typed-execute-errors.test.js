import assert from "node:assert/strict";
import { rm } from "node:fs/promises";
import test from "node:test";
import { startApiServer } from "../dist/server/index.js";
import { ensureTestSecretsBrokerReady, makeTempServicesRoot, writeManifest } from "./test-helpers.js";

// #2048: a guarded-action refusal on v2 execute (here an idempotency key with an unsafe character)
// must reach the operator as a typed 4xx, not as 500 internal_error.
test("AC-2048-1 v2 execute refuses an unsafe idempotency key with a typed 400, not internal_error", async () => {
  const { tempRoot, servicesRoot, workspaceRoot } = await makeTempServicesRoot("core-2048-typed-execute-");
  await writeManifest(servicesRoot, "typed-error-svc", {
    id: "typed-error-svc", name: "typed error fixture", description: "fixture", version: "1.0.0",
    executable: process.execPath, args: ["-e", "setInterval(()=>{},1000)"], healthcheck: { type: "process" },
  });
  await ensureTestSecretsBrokerReady(workspaceRoot);
  const server = await startApiServer({ port: 0, servicesRoot, workspaceRoot });
  const call = async (method, route, body) => {
    const response = await fetch(`${server.url}${route}`, {
      method, headers: { "content-type": "application/json" }, body: body ? JSON.stringify(body) : undefined,
    });
    return { status: response.status, body: await response.json() };
  };
  try {
    const base = "/api/operator/v2/services/typed-error-svc";
    const availability = await call("GET", `${base}/lifecycle-availability`);
    const revision = availability.body.data.definitionRevision;
    const preview = await call("POST", `${base}/preview`, {
      actionId: "service_start", definitionRevision: revision, expectedRevision: revision, input: {},
    });
    assert.equal(preview.status, 200);
    const plan = preview.body.data;
    const execute = await call("POST", `${base}/execute`, {
      planId: plan.planId,
      idempotencyKey: "sl-test-@typed-error-svc-service_start-1",
      confirmationId: plan.confirmation.id,
      confirmationResponse: plan.confirmation.phrase ?? plan.confirmation.phraseKey,
      expectedRevision: plan.expectedRevision ?? revision,
    });
    assert.equal(execute.status, 400, "typed refusal instead of 500");
    assert.equal(execute.body.error.code, "invalid_request");
    assert.notEqual(execute.body.error.code, "internal_error");
    assert.equal(execute.body.error.retryability, "never");
  } finally {
    await server.stop().catch(() => undefined);
    await rm(tempRoot, { recursive: true, force: true });
  }
});
