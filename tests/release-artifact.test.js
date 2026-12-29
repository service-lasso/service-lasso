import { consumeReleaseMetadataToken } from "../scripts/operator-tool-packaging-lib.mjs";
import { diagnoseStagingCase, stagingAssertion, stagingAssertionAsync, stagingStage } from "../scripts/staging-diagnostics.mjs";
import test from "node:test";
import assert from "node:assert/strict";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { mkdir, readFile, rm, stat, writeFile } from "node:fs/promises";
import {
  createTemporaryOutputRoot,
  createReleaseArchive,
  verifyPlatformReleaseArchive,
  stageReleaseArtifact,
  stageBundledReleaseArtifact,
  verifyBundledStagedArtifact,
  stageOperatorCatalog,
  verifyOperatorCatalog,
  verifyStagedArtifact,
} from "../scripts/release-artifact-lib.mjs";

// Both trials build trusted artifacts from this checkout. Never leave the
// workflow credential in the environment inherited by a spawned executable.
const releaseMetadataToken = consumeReleaseMetadataToken();
const repoRoot = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  "..",
);

test("bounded release artifact can be staged and verified", async () => diagnoseStagingCase("bounded_artifact", async () => {
  const outputRoot = await createTemporaryOutputRoot();

  try {
    const staged = await stagingStage("release_stage", () => stageReleaseArtifact({
      repoRoot,
      outputRoot,
    }));

    stagingAssertion("bounded_root_name", () => assert.match(staged.artifactName, /^service-lasso-[0-9A-Za-z.-]+$/));
    stagingAssertion("bounded_runtime_entry", () => assert.equal(staged.manifest.entrypoints.runtime, "dist/index.js"));
    stagingAssertion("bounded_core_entry", () => assert.equal(
      staged.manifest.entrypoints.corePackage,
      "packages/core/index.js",
    ));
    await stagingAssertionAsync("bounded_no_tools", () => assert.rejects(stat(path.join(staged.artifactRoot, "operator-tools")), { code: "ENOENT" }));
    for (const id of ["@cli", "@tui"]) {
      const source = await readFile(path.join(repoRoot, "services", id, "service.json"), "utf8");
      await stagingAssertionAsync("bounded_catalog_copy", async () => assert.equal(await readFile(path.join(staged.artifactRoot, "services", id, "service.json"), "utf8"), source));
      await stagingAssertionAsync("bounded_no_state", () => assert.rejects(stat(path.join(staged.artifactRoot, "services", id, ".state")), { code: "ENOENT" }));
    }
    stagingAssertion("bounded_archives", () => assert.deepEqual(
      staged.platformArchives.map((archive) => archive.archiveName),
      [
        `${staged.artifactName}-win32.zip`,
        `${staged.artifactName}-linux.tar.gz`,
        `${staged.artifactName}-darwin.tar.gz`,
      ],
    ));
    for (const archive of staged.platformArchives) {
      await stat(archive.archivePath);
    }
    stagingAssertion("bounded_sbom_count", () => assert.equal(staged.archiveSBOMs.length, 4));
    for (const sbom of staged.archiveSBOMs) {
      await stagingAssertionAsync("bounded_sbom_file", () => stat(sbom.sbomPath));
      stagingAssertion("bounded_sbom_hash", () => assert.match(sbom.sha256, /^[a-f0-9]{64}$/));
    }

    const verified = await stagingStage("bounded_verification", () => verifyStagedArtifact({
      repoRoot,
      artifactRoot: staged.artifactRoot,
      archivePath: staged.archivePath,
      bootPort: 18182,
      releaseMetadataToken,
    }));

    stagingAssertion("bounded_verified_name", () => assert.equal(verified.artifactName, staged.artifactName));
    stagingAssertion("bounded_verified_clients", () => assert.deepEqual(verified.zipVerification.verifiedOperatorTools.providers.map((tool) => tool.id), ["@cli", "@tui"]));
    stagingAssertion("bounded_verified_platforms", () => assert.deepEqual(verified.platformArchiveVerifications.map((verification) => verification.platform).sort(), ["darwin", "linux"]));
  } finally {
    await rm(outputRoot, { recursive: true, force: true });
  }
}));


test("ordinary catalog staging removes acquired state and rejects pin drift or payloads", async () => {
  const artifactRoot = await createTemporaryOutputRoot();
  try {
    await mkdir(path.join(artifactRoot, "services", "@tui", ".state"), { recursive: true });
    await writeFile(path.join(artifactRoot, "services", "@tui", ".state", "foreign-payload"), "fixture");
    await stageOperatorCatalog({ repoRoot, artifactRoot });
    await assert.rejects(stat(path.join(artifactRoot, "services", "@tui", ".state")), { code: "ENOENT" });
    const file = path.join(artifactRoot, "services", "@tui", "service.json");
    const original = await readFile(file, "utf8");
    for (const change of [
      manifest => { manifest.artifact.platforms = {}; },
      manifest => { delete manifest.artifact.platforms[Object.keys(manifest.artifact.platforms)[0]]; },
      manifest => { Object.values(manifest.artifact.platforms)[0].assetUrl = "https://example.com/substituted"; },
      manifest => { Object.values(manifest.artifact.platforms)[0].command = "./substituted"; },
    ]) {
      const manifest = JSON.parse(original); change(manifest);
      await writeFile(file, JSON.stringify(manifest));
      await assert.rejects(verifyOperatorCatalog({ artifactRoot }), /pins/);
    }
    await writeFile(file, original);
    await mkdir(path.join(artifactRoot, "operator-tools"));
    await assert.rejects(verifyOperatorCatalog({ artifactRoot }), /must not embed/);
  } finally { await rm(artifactRoot, { recursive: true, force: true }); }
});

test("bundled outer archive retains client metadata and clean provider native acquisition", async () => diagnoseStagingCase("bundled_artifact", async () => {
  const outputRoot = await createTemporaryOutputRoot();
  try {
    // Baseline service downloads are independent of the client distribution contract.
    const staged = await stagingStage("release_stage", () => stageBundledReleaseArtifact({ repoRoot, outputRoot, serviceIds: [] }));
    await stagingAssertionAsync("bundled_no_tools", () => assert.rejects(stat(path.join(staged.artifactRoot, "operator-tools")), { code: "ENOENT" }));
    stagingAssertion("bundled_no_manifest_tools", () => assert.equal(staged.manifest.operatorToolsManifest, undefined));
    const verified = await stagingStage("bundled_verification", () => verifyBundledStagedArtifact({ repoRoot, artifactRoot: staged.artifactRoot, archivePath: staged.archivePath, serviceIds: [], releaseMetadataToken }));
    stagingAssertion("bundled_versions_count", () => assert.equal(verified.stableOperatorVersions.length, 2));
    stagingAssertion("bundled_reused_digests", () => assert.ok(verified.stableOperatorVersions.every(row => row.reused && /^[a-f0-9]{64}$/.test(row.archiveSha256))));
  } finally { await rm(outputRoot, { recursive: true, force: true }); }
}));


test("retained archive verification cannot opt out by omitting its receipt declaration", async () => {
  const outputRoot = await createTemporaryOutputRoot();
  const artifactName = "service-lasso-retained-missing-receipt";
  try {
    await mkdir(path.join(outputRoot, artifactName));
    await writeFile(path.join(outputRoot, artifactName, "release-artifact.json"), "{}");
    const archivePath = await createReleaseArchive(outputRoot, artifactName);
    await assert.rejects(verifyPlatformReleaseArchive({ archivePath, artifactName, platform: "linux" }), /ENOENT|operator-tools/);
  } finally { await rm(outputRoot, { recursive: true, force: true }); }
});


test("ordinary bundled options cannot pre-acquire on-demand clients", async () => {
  await assert.rejects(stageBundledReleaseArtifact({ repoRoot, serviceIds: ["@cli"] }), /client pre-acquisition is prohibited/);
  await assert.rejects(stageBundledReleaseArtifact({ repoRoot, serviceIds: ["@tui"] }), /client pre-acquisition is prohibited/);
});
