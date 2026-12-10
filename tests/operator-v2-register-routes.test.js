import test from "node:test";
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { mkdir, mkdtemp, readFile, rm } from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { startApiServer } from "../dist/server/index.js";

const repo = "service-lasso/lasso-node";
const tag = "v1.0.0";
const expectedCommit = "b".repeat(40);
const manifest = {
  id: "register-route-service",
  name: "Register route service",
  description: "Registration route fixture.",
  executable: process.execPath,
  args: ["runtime/register-route-service.mjs"],
  healthcheck: { type: "process" },
  artifact: {
    kind: "archive",
    source: { type: "github-release", repo, tag },
    platforms: {
      win32: { assetName: "register-route.zip", archiveType: "zip", command: "register-route.exe", checksum: { algorithm: "sha256", value: "a".repeat(64) } },
    },
  },
};
const expectedManifestSha256 = createHash("sha256").update(JSON.stringify(manifest)).digest("hex");

function installFetchMock() {
  const original = globalThis.fetch;
  globalThis.fetch = async (input, init) => {
    const url = typeof input === "string" ? input : input instanceof URL ? input.href : input.url;
    if (url === `https://api.github.com/repos/${repo}/git/ref/tags/${tag}`) {
      return new Response(JSON.stringify({ object: { type: "commit", sha: expectedCommit } }), { status: 200 });
    }
    if (url === `https://api.github.com/repos/${repo}/releases/tags/${tag}`) {
      return new Response(JSON.stringify({
        tag_name: tag,
        assets: [{ name: "service.json", browser_download_url: `https://github.com/${repo}/releases/download/${tag}/service.json` }],
      }), { status: 200 });
    }
    if (url === `https://github.com/${repo}/releases/download/${tag}/service.json`) {
      return new Response(JSON.stringify(manifest), { status: 200 });
    }
    return original(input, init);
  };
  return () => { globalThis.fetch = original; };
}

async function makeRoots() {
  const tempRoot = await mkdtemp(path.join(os.tmpdir(), "service-lasso-register-routes-"));
  const workspaceRoot = path.join(tempRoot, "workspace");
  const servicesRoot = path.join(tempRoot, "services");
  await mkdir(workspaceRoot, { recursive: true });
  await mkdir(servicesRoot, { recursive: true });
  return { tempRoot, workspaceRoot, servicesRoot };
}

async function withRuntime(work) {
  const roots = await makeRoots();
  const previous = {};
  for (const [key, name] of [
    ["SERVICE_LASSO_INSTANCE_REGISTRY_PATH", "instances.json"],
    ["SERVICE_LASSO_HOST_PORT_REGISTRY_PATH", "ports.json"],
  ]) {
    previous[key] = process.env[key];
    process.env[key] = path.join(roots.tempRoot, name);
  }
  const restoreFetch = installFetchMock();
  let runtime;
  try {
    runtime = await startApiServer({
      port: 0,
      servicesRoot: roots.servicesRoot,
      workspaceRoot: roots.workspaceRoot,
      runtimeGenerationId: "register-generation-1",
      autostart: false,
    });
    await work({ runtime, roots });
  } finally {
    await runtime?.stop();
    restoreFetch();
    await rm(roots.tempRoot, { recursive: true, force: true });
    for (const [key, value] of Object.entries(previous)) {
      if (value === undefined) delete process.env[key];
      else process.env[key] = value;
    }
  }
}

async function call(runtime, suffix, body) {
  const response = await fetch(`${runtime.url}/api/operator/v2/${suffix}`, {
    ...(body === undefined ? {} : { method: "POST", body: JSON.stringify(body) }),
    headers: { "content-type": "application/json" },
  });
  const text = await response.text();
  assert.doesNotMatch(text, /PRIVATE_CANARY|downloadUrl|targetPath|workspaceRoot|servicesRoot|authorization/i);
  const envelope = JSON.parse(text);
  assert.equal(envelope.contractVersion, "service-lasso-operator.v2", text);
  return { status: response.status, data: envelope.data, error: envelope.error };
}

async function preview(runtime) {
  const available = await call(runtime, "register/availability");
  assert.equal(available.status, 200, JSON.stringify(available));
  const prepared = await call(runtime, "register/preview", {
    expectedRevision: available.data.expectedRevision,
    repo,
    tag,
    expectedCommit,
    expectedManifestSha256,
  });
  assert.equal(prepared.status, 200, JSON.stringify(prepared));
  return { available: available.data, preview: prepared.data };
}

const executeBody = (prepared) => ({
  planId: prepared.planId,
  expectedRevision: prepared.expectedRevision,
  idempotencyKey: "register-route-execute-0001",
  confirmationId: prepared.confirmation.id,
  confirmationResponse: prepared.confirmation.phraseKey,
});

test("register availability reports the allowlist and default discovery stays unchanged", async () => {
  await withRuntime(async ({ runtime }) => {
    const discovery = await fetch(`${runtime.url}/api/operator/v2/discovery`).then((response) => response.text());
    assert.doesNotMatch(discovery, /register/);
    const available = await call(runtime, "register/availability");
    assert.equal(available.status, 200, JSON.stringify(available));
    assert.deepEqual(available.data.availability, { supported: true, available: true, reasonCode: null });
    assert.match(available.data.expectedRevision, /^register-[a-f0-9]{64}$/);
    assert.ok(available.data.allowlist.some((entry) => entry.repo === repo));
    assert.ok(available.data.allowlist.every((entry) => JSON.stringify(Object.keys(entry)) === JSON.stringify(["repo"])));
  });
});

test("register preview validates exact fields, formats, allowlist and stale revisions", async () => {
  await withRuntime(async ({ runtime }) => {
    const { available } = await preview(runtime);
    const base = { expectedRevision: available.expectedRevision, repo, tag, expectedCommit, expectedManifestSha256 };
    const extra = await call(runtime, "register/preview", { ...base, idempotencyKey: "not-allowed" });
    assert.equal(extra.status, 400);
    const missing = { ...base };
    delete missing.expectedRevision;
    assert.equal((await call(runtime, "register/preview", missing)).status, 400);
    assert.equal((await call(runtime, "register/preview", { ...base, repo: "invalid" })).status, 400);
    assert.equal((await call(runtime, "register/preview", { ...base, expectedCommit: "short" })).status, 400);
    assert.equal((await call(runtime, "register/preview", { ...base, expectedManifestSha256: "short" })).status, 400);
    const unapproved = await call(runtime, "register/preview", { ...base, repo: "service-lasso/not-approved" });
    assert.equal(unapproved.status, 403);
    const stale = await call(runtime, "register/preview", { ...base, expectedRevision: "register-stale" });
    assert.equal(stale.status, 409);
    assert.equal(stale.error.code, "revision_conflict");
    const prepared = await call(runtime, "register/preview", base);
    assert.equal(prepared.status, 200, JSON.stringify(prepared));
    assert.equal(prepared.data.selection.repo, repo);
    assert.equal(prepared.data.selection.tag, tag);
    assert.equal(prepared.data.selection.expectedCommit, expectedCommit);
    assert.equal(prepared.data.selection.expectedManifestSha256, expectedManifestSha256);
    assert.equal(prepared.data.selection.targetServiceId, manifest.id);
    assert.equal(prepared.data.confirmation.required, true);
    assert.match(prepared.data.confirmation.id, /^mcp-confirmation-/);
    assert.match(prepared.data.confirmation.phraseKey, /^confirm service-install /);
  });
});

test("register execute refuses a wrong phrase and registers once through durable v2 readback", async () => {
  await withRuntime(async ({ runtime, roots }) => {
    const { preview: prepared } = await preview(runtime);
    const body = executeBody(prepared);
    const wrong = await call(runtime, "register/execute", { ...body, confirmationResponse: "confirm service-install wrongphrase" });
    assert.equal(wrong.status, 409);
    assert.equal(wrong.error.code, "confirmation_required");
    const missing = { ...body };
    delete missing.confirmationId;
    assert.equal((await call(runtime, "register/execute", missing)).status, 400);
    assert.equal((await call(runtime, "register/execute", { ...body, extra: "field" })).status, 400);
    const stale = await call(runtime, "register/execute", { ...body, expectedRevision: "register-stale" });
    assert.equal(stale.status, 409);
    assert.equal(stale.error.code, "revision_conflict");
    const accepted = await call(runtime, "register/execute", body);
    assert.equal(accepted.status, 200, JSON.stringify(accepted));
    assert.equal(accepted.data.kind, "accepted");
    assert.match(accepted.data.operation.operationId, /^sro_[a-f0-9]{32}$/);
    assert.equal(accepted.data.operation.status, "succeeded");
    assert.equal(accepted.data.operation.actionId, "service_registration");
    assert.equal(accepted.data.operation.serviceId, manifest.id);
    const readback = await call(runtime, `operations/${accepted.data.operation.operationId}`);
    assert.equal(readback.status, 200, JSON.stringify(readback));
    assert.equal(readback.data.operation.operationId, accepted.data.operation.operationId);
    assert.equal(readback.data.operation.status, "succeeded");
    assert.equal(readback.data.operation.phase, "completed");
    assert.equal(readback.data.operation.outcome, "succeeded");
    assert.equal(readback.data.operation.serviceId, manifest.id);
    const replay = await call(runtime, "register/execute", body);
    assert.equal(replay.status, 200, JSON.stringify(replay));
    assert.equal(replay.data.operation.operationId, accepted.data.operation.operationId);
    const installed = JSON.parse(await readFile(path.join(roots.servicesRoot, manifest.id, "service.json"), "utf8"));
    assert.equal(installed.id, manifest.id);
  });
});
