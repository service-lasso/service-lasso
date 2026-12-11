import test from "node:test";
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { mkdtemp, rm } from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import {
  handleOperatorV2Register,
  prepareOperatorV2RegisterPreview,
  projectOperatorV2RegistrationOperation,
  registrationRevision,
  restoreOperatorV2RegisterPreview,
} from "../dist/server/operator-v2-register.js";

const manifest = {
  id: "register-unit-service",
  name: "Register unit service",
  description: "Registration unit fixture.",
  executable: process.execPath,
  args: ["runtime/register-unit-service.mjs"],
  healthcheck: { type: "process" },
  artifact: {
    kind: "archive",
    source: { type: "github-release", repo: "service-lasso/lasso-node", tag: "v1.0.0" },
    platforms: {
      win32: { assetName: "register-unit.zip", archiveType: "zip", command: "register-unit.exe", checksum: { algorithm: "sha256", value: "a".repeat(64) } },
    },
  },
};

function installFetchMock() {
  const original = globalThis.fetch;
  globalThis.fetch = async (input) => {
    const url = typeof input === "string" ? input : input instanceof URL ? input.href : input.url;
    if (url === "https://api.github.com/repos/service-lasso/lasso-node/git/ref/tags/v1.0.0") {
      return new Response(JSON.stringify({ object: { type: "commit", sha: "b".repeat(40) } }), { status: 200 });
    }
    if (url === "https://api.github.com/repos/service-lasso/lasso-node/releases/tags/v1.0.0") {
      return new Response(JSON.stringify({
        tag_name: "v1.0.0",
        assets: [{ name: "service.json", browser_download_url: "https://github.com/service-lasso/lasso-node/releases/download/v1.0.0/service.json" }],
      }), { status: 200 });
    }
    if (url === "https://github.com/service-lasso/lasso-node/releases/download/v1.0.0/service.json") {
      return new Response(JSON.stringify(manifest), { status: 200 });
    }
    throw new Error(`unexpected fetch: ${url}`);
  };
  return () => { globalThis.fetch = original; };
}

function selection() {
  return {
    repo: "service-lasso/lasso-node",
    tag: "v1.0.0",
    expectedCommit: "b".repeat(40),
    expectedManifestSha256: createHash("sha256").update(JSON.stringify(manifest)).digest("hex"),
  };
}

test("availability reports permission state and the public allowlist only", async () => {
  const context = { workspaceRoot: "/tmp/unused-register-unit", servicesRoot: "/tmp/unused-register-unit-services", generation: "generation-1" };
  const authorization = { actor: { actorId: "actor-1", clientId: "client-1" } };
  const actor = { id: "actor-1", permissions: ["*"] };
  const denied = await handleOperatorV2Register({
    context, authorization, actor, permitted: false, mode: "availability",
    enforceRegistration: () => { throw new Error("availability must not enforce"); },
  });
  assert.deepEqual(denied.availability, { supported: true, available: false, reasonCode: "permission_denied" });
  assert.equal(denied.expectedRevision, registrationRevision(context));
  assert.ok(denied.allowlist.some((entry) => entry.repo === "service-lasso/lasso-node"));
  assert.ok(denied.allowlist.every((entry) => JSON.stringify(Object.keys(entry)) === JSON.stringify(["repo"])));
  const allowed = await handleOperatorV2Register({
    context, authorization, actor, permitted: true, mode: "availability",
    enforceRegistration: () => { throw new Error("availability must not enforce"); },
  });
  assert.deepEqual(allowed.availability, { supported: true, available: true, reasonCode: null });
});

test("preview validates formats, allowlist and policy revision", async () => {
  const root = await mkdtemp(path.join(os.tmpdir(), "service-lasso-register-unit-"));
  const context = { workspaceRoot: path.join(root, "workspace"), servicesRoot: path.join(root, "services"), generation: "generation-1" };
  const restoreFetch = installFetchMock();
  try {
    const revision = registrationRevision(context);
    const base = { expectedRevision: revision, ...selection() };
    await assert.rejects(prepareOperatorV2RegisterPreview(context, { ...base, expectedRevision: "register-stale" }), (error) => error.code === "revision_conflict");
    await assert.rejects(prepareOperatorV2RegisterPreview(context, { ...base, repo: "not-an-owner-repo" }), (error) => error.code === "invalid_repo");
    await assert.rejects(prepareOperatorV2RegisterPreview(context, { ...base, expectedCommit: "short" }), (error) => error.code === "invalid_expected_commit");
    await assert.rejects(prepareOperatorV2RegisterPreview(context, { ...base, expectedManifestSha256: "short" }), (error) => error.code === "invalid_expected_manifest_sha256");
    await assert.rejects(prepareOperatorV2RegisterPreview(context, { ...base, repo: "service-lasso/not-approved" }), (error) => error.code === "unapproved_release");
    const prepared = await prepareOperatorV2RegisterPreview(context, base);
    assert.equal(prepared.selection.repo, base.repo);
    assert.equal(prepared.selection.targetServiceId, manifest.id);
    const plan = await prepared.facade.preflight("service_install", prepared.parameters);
    assert.equal(plan.executable, true);
    assert.equal(plan.revision, revision);
    const restored = await restoreOperatorV2RegisterPreview(context, prepared.previewId, {
      actor: { id: "actor-1", permissions: ["*"] },
      idempotencyKey: "register-unit-execute-0001",
      register: async ({ request }) => ({ id: "sro_" + "0".repeat(32), kind: "service_registration", status: "completed", replayed: false,
        actorId: "actor-1", repo: request.repo, tag: request.tag, sourceCommit: request.expectedCommit, serviceId: manifest.id,
        version: null, createdAt: new Date().toISOString(), completedAt: new Date().toISOString(), errorCode: null }),
    });
    const executed = await restored.facade.execute("service_install", restored.parameters, plan);
    assert.equal(executed.ok, true);
    assert.deepEqual(executed.targets, [manifest.id]);
  } finally {
    restoreFetch();
    await rm(root, { recursive: true, force: true });
  }
});

test("durable registration operations project into the operator/v2 operation shape", () => {
  const createdAt = "2026-12-10T00:00:00.000Z";
  const completedAt = "2026-12-10T00:00:05.000Z";
  const base = {
    id: "sro_" + "a".repeat(32), kind: "service_registration", replayed: false, actorId: "actor-1",
    repo: "service-lasso/lasso-node", tag: "v1.0.0", sourceCommit: "b".repeat(40), serviceId: "register-unit-service",
    version: null, createdAt, completedAt, errorCode: null,
  };
  const succeeded = projectOperatorV2RegistrationOperation({ ...base, status: "completed" });
  assert.equal(succeeded.status, "succeeded");
  assert.equal(succeeded.phase, "completed");
  assert.equal(succeeded.outcome, "succeeded");
  assert.equal(succeeded.serviceId, "register-unit-service");
  assert.equal(succeeded.actionId, "service_registration");
  const conflict = projectOperatorV2RegistrationOperation({ ...base, status: "conflict", errorCode: "target_manifest_exists" });
  assert.equal(conflict.status, "failed");
  assert.equal(conflict.outcome, "failed");
  const unknown = projectOperatorV2RegistrationOperation({ ...base, status: "unknown", completedAt: null, errorCode: "registration_interrupted" });
  assert.equal(unknown.status, "unknown_after_crash");
  assert.equal(unknown.outcome, "unknown_after_crash");
});
