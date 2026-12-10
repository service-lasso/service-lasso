import test from "node:test";
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { mkdtemp, mkdir, readFile, writeFile, rm, symlink } from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { pathToFileURL } from "node:url";
import { CURRENT_CLI_RELEASE, CURRENT_TUI_RELEASE, assertStableProviderPins } from "../scripts/operator-tool-packaging-lib.mjs";
const hash = bytes => createHash("sha256").update(bytes).digest("hex");
const encode = value => Buffer.from(JSON.stringify(value));

// Controlled tiny producer bytes exercise the real stager/readback logic.
// Published-byte and executable proof is a separate real release consumer gate.
async function fixture() {
  const root = await mkdtemp(path.join(os.tmpdir(), "operator-stable-ga-"));
  const held = new Map(), pins = {};
  let assetId = 1;
  for (const [kind, source] of [["cli", CURRENT_CLI_RELEASE], ["tui", CURRENT_TUI_RELEASE]]) {
    const pin = structuredClone(source);
    const service = { id: `@${kind}`, role: "provider", autostart: false, enabled: true, version: pin.version,
      artifact: { source: { type: "github-release", repo: pin.repository, tag: pin.tag }, platforms: {} } };
    for (const asset of pin.assets.filter(asset => asset.platform)) {
      const bytes = Buffer.from(`${kind} controlled archive ${asset.platform}`);
      held.set(`${kind}/${asset.name}`, bytes); asset.sha256 = hash(bytes); asset.size = bytes.length;
      if (asset.platform !== "portable") {
        const platform = kind === "tui" ? asset.platform.replace("amd64", "x64") : asset.platform;
        service.artifact.platforms[platform] = { assetName: asset.name, sha256: asset.sha256, archiveType: platform.startsWith("win32-") ? "zip" : "tar.gz",
          assetUrl: `https://github.com/${pin.repository}/releases/download/${pin.tag}/${asset.name}`,
          command: `./${kind === "cli" ? "service-lassoctl" : "service-lasso-tui"}${platform.startsWith("win32-") ? ".exe" : ""}` };
      }
    }
    const manifest = pin.assets.find(asset => asset.name === "service.json");
    const bytes = encode(service); manifest.sha256 = hash(bytes); manifest.size = bytes.length; held.set(`${kind}/service.json`, bytes);
    const checksum = Buffer.from(pin.assets.filter(asset => asset.name !== "SHA256SUMS.txt").map(asset => `${asset.sha256}  ${asset.name}\n`).join(""));
    const sums = pin.assets.find(asset => asset.name === "SHA256SUMS.txt"); sums.sha256 = hash(checksum); sums.size = checksum.length; held.set(`${kind}/SHA256SUMS.txt`, checksum);
    for (const asset of pin.assets) asset.id = assetId++;
    pins[kind] = pin;
    await mkdir(path.join(root, "services", `@${kind}`), { recursive: true });
    await writeFile(path.join(root, "services", `@${kind}`, "service.json"), bytes);
  }
  const original = await readFile(new URL("../scripts/operator-tool-packaging-lib.mjs", import.meta.url), "utf8");
  const from = original.indexOf("export const CURRENT_TUI_RELEASE ="), until = original.indexOf("export function assertExactToolRelease");
  let source = original.slice(0, from) + `export const CURRENT_TUI_RELEASE = ${JSON.stringify(pins.tui)};\nexport const CURRENT_CLI_RELEASE = ${JSON.stringify(pins.cli)};\n` + original.slice(until);
  source = source.replaceAll(/from "(\.\/[^"]+)"/gu, (_, specifier) => `from ${JSON.stringify(new URL(`../scripts/${specifier.slice(2)}`, import.meta.url).href)}`);
  const modulePath = path.join(root, "operator-tool-packaging-lib.mjs"); await writeFile(modulePath, source);
  const api = await import(pathToFileURL(modulePath).href);
  const requests = [];
  async function fetchImpl(url, options = {}) {
    url = new URL(url); requests.push({ url: url.href, authorization: options.headers?.authorization });
    const kind = url.pathname.includes("service-lasso-cli") ? "cli" : "tui", pin = pins[kind];
    if (url.hostname === "api.github.com") {
      if (url.pathname.includes("/git/ref/")) return Response.json({ ref: `refs/tags/${pin.tag}`, object: { sha: pin.targetCommit, type: "commit" } });
      return Response.json({ id: pin.releaseId, tag_name: pin.tag, target_commitish: pin.targetCommit, immutable: true, prerelease: false, draft: false,
        assets: pin.assets.map(asset => ({ ...asset, digest: `sha256:${asset.sha256}`, url: `https://api.github.com/repos/${pin.repository}/releases/assets/${asset.id}`,
          browser_download_url: `https://github.com/${pin.repository}/releases/download/${pin.tag}/${asset.name}` })) });
    }
    return new Response(held.get(`${kind}/${url.pathname.split("/").at(-1)}`));
  }
  return { root, api, pins, held, requests, fetchImpl, stage: options => api.stageOperatorTools({ artifactRoot: root, repoRoot: root, fetchImpl, releaseMetadataToken: "private-test-metadata-token", ...options }), cleanup: () => rm(root, { recursive: true, force: true }) };
}

test("GA-2089 source-owned catalogs are deeply frozen", () => {
  for (const pin of [CURRENT_CLI_RELEASE, CURRENT_TUI_RELEASE]) {
    assert.ok(Object.isFrozen(pin)); assert.ok(Object.isFrozen(pin.assets)); assert.ok(pin.assets.every(Object.isFrozen));
    assert.throws(() => { pin.assets[0].sha256 = "a".repeat(64); }, TypeError);
  }
});
test("GA-2089 stable default pins agree with actual provider definitions", async () => { await assertStableProviderPins(path.resolve()); });
test("GA-2089 complete stable GA inventory roundtrips and remains ineligible for protected v3", async () => {
  const f = await fixture();
  try {
    const manifest = await f.stage();
    assert.equal(manifest.schemaVersion, "service-lasso.operator-tools.v4");
    assert.deepEqual(manifest.tools.map(tool => tool.receiptKind), ["stable-ga", "stable-ga"]);
    assert.equal(manifest.tools[0].assets.length, 7); assert.equal(manifest.tools[1].assets.length, 5);
    assert.deepEqual((await f.api.verifyRetainedOperatorTools({ artifactRoot: f.root })).manifest, manifest);
    manifest.tools[0].asset.sha256 = "a".repeat(64);
    assert.notEqual(f.api.CURRENT_CLI_RELEASE.assets.find(row => row.platform === "portable").sha256, manifest.tools[0].asset.sha256);
    assert.equal((await f.api.verifyRetainedOperatorTools({ artifactRoot: f.root })).manifest.tools[0].asset.sha256, f.pins.cli.assets.find(row => row.platform === "portable").sha256);
    await assert.rejects(f.api.verifyRetainedOperatorTools({ artifactRoot: f.root, requireProtected: true }), /protected/);
    assert.ok(f.requests.filter(row => row.url.startsWith("https://api.github.com/")).every(row => row.authorization === "Bearer private-test-metadata-token"));
    assert.ok(f.requests.filter(row => !row.url.startsWith("https://api.github.com/")).every(row => row.authorization === undefined));
  } finally { await f.cleanup(); }
});
for (const [name, mutate] of [
  ["mutable release", m => { m.immutable = false; }], ["prerelease", m => { m.prerelease = true; }], ["draft", m => { m.draft = true; }],
  ["wrong commit", m => { m.target_commitish = "a".repeat(40); }], ["wrong release ID", m => { m.id++; }],
  ["missing asset", m => { m.assets.pop(); }], ["extra asset", m => { m.assets.push(m.assets[0]); }],
  ["duplicate asset", m => { m.assets[1] = m.assets[0]; }], ["wrong asset ID", m => { m.assets[0].id++; }],
  ["wrong asset size", m => { m.assets[0].size++; }], ["wrong asset digest", m => { m.assets[0].digest = `sha256:${"a".repeat(64)}`; }],
  ["credential redirect URL", m => { m.assets[0].url = "https://example.invalid/"; }],
]) test(`GA-2089 rejects ${name} before asset acquisition`, async () => {
  const f = await fixture(); try {
    const fetchImpl = async (url, options) => { const response = await f.fetchImpl(url, options); const metadata = await response.json(); mutate(metadata); return Response.json(metadata); };
    await assert.rejects(f.stage({ fetchImpl }), /identity|inventory/);
    assert.ok(f.requests.every(row => row.url.startsWith("https://api.github.com/")));
  } finally { await f.cleanup(); }
});
for (const [name, mutate] of [
  ["extra receipt field", m => { m.accepted = true; }], ["forged protected receipt", m => { m.tools[0].receiptKind = "protected-immutable"; }],
  ["path traversal", m => { m.tools[1].assets[0].relativePath = "../escape"; }], ["pin drift", m => { m.tools[0].tag = "latest"; }],
  ["missing platform", m => { m.tools[1].assets.pop(); }], ["rebound digest", m => { m.tools[1].assets[0].sha256 = "a".repeat(64); }],
]) test(`GA-2089 retained receipt rejects ${name}`, async () => {
  const f = await fixture(); try { const manifest = await f.stage(); mutate(manifest);
    await writeFile(path.join(f.root, "operator-tools/manifest.json"), encode(manifest));
    await assert.rejects(f.api.verifyRetainedOperatorTools({ artifactRoot: f.root }), /catalog/);
  } finally { await f.cleanup(); }
});
for (const mode of ["substituted-bytes", "symlink", "extra-file", "provider-drift", "tag-drift"]) test(`GA-2089 rejects ${mode}`, async () => {
  const f = await fixture(); try {
    if (mode === "provider-drift") { const p = path.join(f.root, "services/@cli/service.json"); const m = JSON.parse(await readFile(p)); m.artifact.source.tag = "latest"; await writeFile(p, encode(m)); await assert.rejects(f.stage(), /pins differ/); assert.equal(f.requests.length, 0); return; }
    if (mode === "tag-drift") { await assert.rejects(f.stage({ fetchImpl: async (url, options) => { const r = await f.fetchImpl(url, options); const m = await r.json(); if (new URL(url).pathname.includes("/git/ref/")) m.object.sha = "a".repeat(40); return Response.json(m); } }), /source identity mismatch/); return; }
    const manifest = await f.stage(); const asset = path.join(f.root, manifest.tools[1].assets[0].relativePath);
    if (mode === "substituted-bytes") await writeFile(asset, "substituted");
    if (mode === "symlink") { await rm(asset); await symlink(path.join(f.root, "services/@tui/service.json"), asset); }
    if (mode === "extra-file") await writeFile(path.join(f.root, "operator-tools/service-lasso-tui/extra"), "extra");
    await assert.rejects(f.api.verifyRetainedOperatorTools({ artifactRoot: f.root }), /checksum|regular|inventory/);
  } finally { await f.cleanup(); }
});
