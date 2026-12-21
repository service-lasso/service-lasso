import test from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { CURRENT_CLI_RELEASE, CURRENT_TUI_RELEASE } from "../scripts/operator-tool-packaging-lib.mjs";
import { selectArtifactPlatform } from "../dist/runtime/setup/artifact-platform.js";
import { serviceArtifactSupportsHostPlatform } from "../dist/runtime/cli/bootstrap.js";
import { getExpectedServiceLockfileEntry } from "../dist/runtime/lockfile/service-lockfile.js";

for (const [id, pin, binary, hosts] of [
  ["@cli", CURRENT_CLI_RELEASE, "service-lassoctl", ["darwin-arm64", "darwin-x64", "linux-arm64", "linux-x64", "win32-arm64", "win32-x64"]],
  ["@tui", CURRENT_TUI_RELEASE, "service-lasso-tui", ["darwin-arm64", "darwin-x64", "linux-arm64", "linux-x64", "win32-x64"]],
]) {
  const manifest = JSON.parse(await readFile(new URL(`../services/${id}/service.json`, import.meta.url), "utf8"));
  test(`AC-2179-1/2 ${id} exposes exactly the immutable published host pins`, () => {
    assert.equal(manifest.id, id);
    assert.equal(manifest.role, "provider");
    assert.equal(manifest.enabled, true);
    assert.notEqual(manifest.autostart, true);
    assert.equal(manifest.version, pin.version);
    assert.deepEqual(manifest.artifact.source, { type: "github-release", repo: pin.repository, tag: pin.tag });
    assert.deepEqual(Object.keys(manifest.artifact.platforms).sort(), hosts);
    const assets = pin.assets.filter(asset => asset.platform && asset.platform !== "portable");
    assert.deepEqual(assets.map(asset => asset.platform.replace(/-amd64$/u, "-x64")).sort(), hosts);
    for (const asset of assets) {
      const host = asset.platform.replace(/-amd64$/u, "-x64");
      const windows = host.startsWith("win32-");
      assert.deepEqual(manifest.artifact.platforms[host], {
        assetName: asset.name,
        archiveType: windows ? "zip" : "tar.gz",
        command: `./${binary}${windows ? ".exe" : ""}`,
        args: [],
        assetUrl: `https://github.com/${pin.repository}/releases/download/${pin.tag}/${asset.name}`,
        sha256: asset.sha256,
        checksum: { algorithm: "sha256", assetName: "SHA256SUMS.txt" },
      });
    }
  });
  test(`AC-2179-3 ${id} selects exact hosts and rejects unpublished architectures`, () => {
    const service = { serviceRoot: "/unused/provider", manifestPath: "/unused/provider/service.json", manifest };
    for (const host of hosts) {
      const [platform, arch] = host.split("-");
      assert.equal(selectArtifactPlatform(manifest.artifact.platforms, platform, arch).platformKey, host);
      assert.equal(serviceArtifactSupportsHostPlatform(service, platform, arch), true);
      assert.equal(getExpectedServiceLockfileEntry(service, platform, arch).platform, host);
    }
    for (const [platform, arch] of [["linux", "s390x"], ["freebsd", "x64"], ["win32", "ia32"], ...(id === "@tui" ? [["win32", "arm64"]] : [])]) {
      assert.equal(selectArtifactPlatform(manifest.artifact.platforms, platform, arch), null);
      assert.equal(serviceArtifactSupportsHostPlatform(service, platform, arch), false);
      assert.equal(getExpectedServiceLockfileEntry(service, platform, arch), null);
    }
  });
}
