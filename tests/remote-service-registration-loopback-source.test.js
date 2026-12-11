import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { once } from "node:events";
import { createServer } from "node:http";
import { mkdtemp, readFile, rm } from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import test from "node:test";
import {
  parseReleaseRegistrationLoopbackOrigin,
  previewReleasedServiceRegistration,
  registerReleasedService,
} from "../dist/runtime/operator/remote-service-registration.js";
import { registrationRevision } from "../dist/server/operator-v2-register.js";
import { createApiServer } from "../dist/server/index.js";

const repo = "service-lasso/lasso-archive";
const tag = "v9.9.9-e2e";
const commit = "c".repeat(40);
function manifestFor() {
  return {
    id: "loopback-release-service",
    name: "Loopback release service",
    description: "Owned loopback release fixture.",
    executable: process.execPath,
    args: ["-e", "setInterval(()=>{},1000)"],
    healthcheck: { type: "process" },
    artifact: {
      kind: "archive",
      source: { type: "github-release", repo, tag },
      platforms: { linux: { assetName: "svc.tar.gz", archiveType: "tar.gz", command: "svc", checksum: { algorithm: "sha256", value: "d".repeat(64) } } },
    },
  };
}

async function startReleaseFixture({ assetUrl } = {}) {
  const manifestBytes = JSON.stringify(manifestFor());
  const seen = [];
  let origin;
  const server = createServer((request, response) => {
    seen.push({ url: request.url, authorization: request.headers.authorization ?? null });
    response.setHeader("content-type", "application/json");
    if (request.url === `/repos/${repo}/git/ref/tags/${encodeURIComponent(tag)}`) {
      response.end(JSON.stringify({ object: { type: "commit", sha: commit } }));
    } else if (request.url === `/repos/${repo}/releases/tags/${encodeURIComponent(tag)}`) {
      response.end(JSON.stringify({ tag_name: tag, assets: [{ name: "service.json", browser_download_url: assetUrl ?? `${origin}/assets/service.json` }] }));
    } else if (request.url === "/assets/service.json") {
      response.end(manifestBytes);
    } else {
      response.statusCode = 404;
      response.end("{}");
    }
  });
  server.listen(0, "127.0.0.1");
  await once(server, "listening");
  origin = `http://127.0.0.1:${server.address().port}`;
  return {
    origin, seen, manifestSha256: createHash("sha256").update(manifestBytes).digest("hex"),
    close: async () => { server.close(); server.closeAllConnections?.(); await once(server, "close"); },
  };
}

test("loopback release source accepts only explicit IPv4 loopback HTTP origins", () => {
  assert.equal(parseReleaseRegistrationLoopbackOrigin(undefined), undefined);
  assert.deepEqual(parseReleaseRegistrationLoopbackOrigin("http://127.0.0.1:4321"), { loopbackOrigin: "http://127.0.0.1:4321" });
  for (const value of [
    "https://api.github.com", "https://127.0.0.1:4321", "http://localhost:4321", "http://127.0.0.1",
    "http://127.0.0.1:0", "http://127.0.0.1:70000", "http://127.0.0.1:4321/", "http://user@127.0.0.1:4321",
    "http://10.0.0.1:4321", "http://[::1]:4321", "http://127.0.0.2:4321", "", null, 4321, {},
  ]) {
    assert.throws(() => parseReleaseRegistrationLoopbackOrigin(value), /127\.0\.0\.1/u, String(value));
  }
});

test("createApiServer refuses a non-loopback registration release origin", () => {
  assert.throws(() => createApiServer({ operatorReleaseRegistrationLoopbackOriginForTests: "https://evil.example" }), /127\.0\.0\.1/u);
});

test("loopback release source registers hermetically without sending GitHub credentials", async () => {
  const root = await mkdtemp(path.join(os.tmpdir(), "service-lasso-loopback-release-"));
  const fixture = await startReleaseFixture();
  const previousToken = process.env.GITHUB_TOKEN;
  process.env.GITHUB_TOKEN = "sentinel-not-a-real-token";
  try {
    const releaseSource = parseReleaseRegistrationLoopbackOrigin(fixture.origin);
    const selection = { repo, tag, expectedCommit: commit, expectedManifestSha256: fixture.manifestSha256 };
    assert.deepEqual(await previewReleasedServiceRegistration(selection, releaseSource), { serviceId: "loopback-release-service", version: null });
    const operation = await registerReleasedService({
      workspaceRoot: path.join(root, "workspace"), servicesRoot: path.join(root, "services"),
      actor: { id: "loopback-release-actor" }, request: { ...selection, idempotencyKey: "loopback-release-0001" }, releaseSource,
    });
    assert.equal(operation.status, "completed");
    const written = JSON.parse(await readFile(path.join(root, "services", "loopback-release-service", "service.json"), "utf8"));
    assert.equal(written.id, "loopback-release-service");
    assert.ok(fixture.seen.length >= 3);
    assert.ok(fixture.seen.every((row) => row.authorization === null), "no credential may reach the loopback fixture");
  } finally {
    if (previousToken === undefined) delete process.env.GITHUB_TOKEN; else process.env.GITHUB_TOKEN = previousToken;
    await fixture.close();
    await rm(root, { recursive: true, force: true });
  }
});

test("loopback release source refuses manifest assets outside its own origin", async () => {
  const fixture = await startReleaseFixture({ assetUrl: "https://github.com/service-lasso/lasso-archive/releases/download/v9.9.9-e2e/service.json" });
  try {
    await assert.rejects(
      previewReleasedServiceRegistration({ repo, tag, expectedCommit: commit, expectedManifestSha256: fixture.manifestSha256 }, parseReleaseRegistrationLoopbackOrigin(fixture.origin)),
      (error) => error.code === "release_manifest_mismatch",
    );
  } finally {
    await fixture.close();
  }
});

test("production registration stays locked to api.github.com and GitHub HTTPS assets", async () => {
  const originalFetch = globalThis.fetch;
  const urls = [];
  globalThis.fetch = async (input) => {
    const url = typeof input === "string" ? input : input instanceof URL ? input.href : input.url;
    urls.push(url);
    if (url.endsWith("/git/ref/tags/v9.9.9-e2e")) return new Response(JSON.stringify({ object: { type: "commit", sha: commit } }), { status: 200 });
    if (url.endsWith("/releases/tags/v9.9.9-e2e")) return new Response(JSON.stringify({ tag_name: tag, assets: [{ name: "service.json", browser_download_url: "http://127.0.0.1:9/assets/service.json" }] }), { status: 200 });
    throw new Error(`unexpected fetch: ${url}`);
  };
  try {
    await assert.rejects(
      previewReleasedServiceRegistration({ repo, tag, expectedCommit: commit, expectedManifestSha256: "e".repeat(64) }),
      (error) => error.code === "release_manifest_mismatch",
    );
    assert.deepEqual(urls, [
      `https://api.github.com/repos/${repo}/git/ref/tags/v9.9.9-e2e`,
      `https://api.github.com/repos/${repo}/releases/tags/v9.9.9-e2e`,
    ]);
  } finally {
    globalThis.fetch = originalFetch;
  }
});

test("registration policy revision is unchanged when no test release source is configured", () => {
  const base = { workspaceRoot: "/tmp/ws", servicesRoot: "/tmp/sv", generation: "g1" };
  assert.equal(registrationRevision({ ...base }), registrationRevision({ ...base, releaseSource: undefined }));
  assert.notEqual(registrationRevision(base), registrationRevision({ ...base, releaseSource: { loopbackOrigin: "http://127.0.0.1:4321" } }));
});
