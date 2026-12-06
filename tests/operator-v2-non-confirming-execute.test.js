import assert from "node:assert/strict";
import { rm } from "node:fs/promises";
import test from "node:test";
import { startApiServer } from "../dist/server/index.js";
import { ensureTestSecretsBrokerReady, makeTempServicesRoot, writeManifest } from "./test-helpers.js";

// #2078: a server-issued operator/v2 preview that needs no confirmation (update_check) must execute
// through the documented preview/execute flow without a confirmation phrase, bound to its plan,
// service and revision, while actions that require confirmation keep refusing without one.
async function fixture(prefix) {
  const { tempRoot, servicesRoot, workspaceRoot } = await makeTempServicesRoot(prefix);
  for (const id of ["update-check-svc", "other-svc"]) {
    await writeManifest(servicesRoot, id, {
      id, name: `${id} fixture`, description: "fixture", version: "1.0.0",
      executable: process.execPath, args: ["-e", "setInterval(()=>{},1000)"], healthcheck: { type: "process" },
    });
  }
  await ensureTestSecretsBrokerReady(workspaceRoot);
  const server = await startApiServer({ port: 0, servicesRoot, workspaceRoot });
  const call = async (method, route, body) => {
    const response = await fetch(`${server.url}${route}`, {
      method, headers: { "content-type": "application/json" }, body: body ? JSON.stringify(body) : undefined,
    });
    return { status: response.status, body: await response.json() };
  };
  const preview = async (serviceId, actionId) => {
    const base = `/api/operator/v2/services/${serviceId}`;
    const availability = await call("GET", `${base}/lifecycle-availability`);
    assert.equal(availability.status, 200, JSON.stringify(availability.body));
    const revision = availability.body.data.definitionRevision;
    const result = await call("POST", `${base}/preview`, { actionId, definitionRevision: revision, expectedRevision: revision, input: {} });
    assert.equal(result.status, 200, JSON.stringify(result.body));
    return result.body.data;
  };
  return { call, preview, cleanup: async () => { await server.stop().catch(() => undefined); await rm(tempRoot, { recursive: true, force: true }); } };
}

test("#2078 non-confirming update_check preview executes without a confirmation phrase, once", async () => {
  const f = await fixture("core-2078-update-check-");
  try {
    const plan = await f.preview("update-check-svc", "update_check");
    assert.equal(plan.confirmation.required, false);
    const request = { planId: plan.planId, idempotencyKey: "core-2078-update-check-01", expectedRevision: plan.expectedRevision, confirmationId: null, confirmationResponse: null };
    const executed = await f.call("POST", "/api/operator/v2/services/update-check-svc/execute", request);
    assert.equal(executed.status, 200, JSON.stringify(executed.body));
    assert.equal(executed.body.data.kind, "accepted");
    const operationId = executed.body.data.operation.operationId;
    assert.equal(executed.body.data.operation.actionId, "update_check");
    assert.equal(executed.body.data.operation.serviceId, "update-check-svc");
    assert.deepEqual(executed.body.data.operation.targets, ["update-check-svc"]);
    // Omitting the confirmation fields entirely is the same request.
    const { confirmationId: _id, confirmationResponse: _response, ...omitted } = request;
    const replay = await f.call("POST", "/api/operator/v2/services/update-check-svc/execute", omitted);
    assert.equal(replay.status, 200, JSON.stringify(replay.body));
    assert.equal(replay.body.data.operation.operationId, operationId, "single execution per idempotency key");
    let readback;
    for (let attempt = 0; attempt < 200; attempt++) {
      readback = await f.call("GET", `/api/operator/v2/operations/${operationId}`);
      if (readback.body.data?.operation?.outcome !== null) break;
      await new Promise(resolve => setTimeout(resolve, 25));
    }
    assert.equal(readback.status, 200, JSON.stringify(readback.body));
    assert.notEqual(readback.body.data.operation.outcome, null, JSON.stringify(readback.body));
  } finally { await f.cleanup(); }
});

test("#2078 execution without a phrase stays bound to plan, service and revision", async () => {
  const f = await fixture("core-2078-binding-");
  try {
    const plan = await f.preview("update-check-svc", "update_check");
    const base = { idempotencyKey: "core-2078-binding-key-01", expectedRevision: plan.expectedRevision };
    const tampered = await f.call("POST", "/api/operator/v2/services/update-check-svc/execute", { ...base, planId: "mcp-plan-00000000000000000000000000000000" });
    assert.equal(tampered.status, 409);
    assert.equal(tampered.body.error.code, "confirmation_required");
    const otherPlan = await f.preview("other-svc", "update_check");
    assert.notEqual(otherPlan.planId, plan.planId);
    const otherService = await f.call("POST", "/api/operator/v2/services/other-svc/execute", { ...base, planId: plan.planId, expectedRevision: otherPlan.expectedRevision });
    assert.equal(otherService.status, 409, "plan for one service cannot execute against another");
    assert.equal(otherService.body.error.code, "confirmation_required");
    const stale = await f.call("POST", "/api/operator/v2/services/update-check-svc/execute", { ...base, planId: plan.planId, expectedRevision: "stale-revision" });
    assert.equal(stale.status, 409);
    assert.equal(stale.body.error.code, "revision_conflict");
    const missingPlan = await f.call("POST", "/api/operator/v2/services/update-check-svc/execute", base);
    assert.equal(missingPlan.status, 400);
    assert.equal(missingPlan.body.error.code, "invalid_request");
    const halfConfirmation = await f.call("POST", "/api/operator/v2/services/update-check-svc/execute", { ...base, planId: plan.planId, confirmationId: "confirmation-x" });
    assert.equal(halfConfirmation.status, 400);
    assert.equal(halfConfirmation.body.error.code, "invalid_request");
  } finally { await f.cleanup(); }
});

test("#2078 confirming actions still refuse execution without the confirmation phrase", async () => {
  const f = await fixture("core-2078-guarded-");
  try {
    for (const actionId of ["service_start", "update_download"]) {
      let plan;
      try { plan = await f.preview("update-check-svc", actionId); } catch { continue; }
      if (!plan.confirmation.required) continue;
      const refused = await f.call("POST", "/api/operator/v2/services/update-check-svc/execute", {
        planId: plan.planId, idempotencyKey: `core-2078-guarded-${actionId}`.replaceAll("_", "-"), expectedRevision: plan.expectedRevision,
        confirmationId: null, confirmationResponse: null,
      });
      assert.equal(refused.status, 409, JSON.stringify(refused.body));
      assert.equal(refused.body.error.code, "confirmation_required");
    }
    const start = await f.preview("update-check-svc", "service_start");
    assert.equal(start.confirmation.required, true, "service_start preview must still require confirmation");
    const lifecycle = await f.call("GET", "/api/services/update-check-svc");
    assert.notEqual(lifecycle.body?.service?.lifecycle?.running ?? lifecycle.body?.lifecycle?.running, true, "no unconfirmed start happened");
  } finally { await f.cleanup(); }
});
