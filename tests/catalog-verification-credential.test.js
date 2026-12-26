import test from "node:test";
import assert from "node:assert/strict";
import { rm } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import { consumeReleaseMetadataToken } from "../scripts/operator-tool-packaging-lib.mjs";
import {
  createTemporaryOutputRoot, stageReleaseArtifact, stageBundledReleaseArtifact,
  verifyStagedArtifact, verifyBundledStagedArtifact,
} from "../scripts/release-artifact-lib.mjs";

const repoRoot = fileURLToPath(new URL("../", import.meta.url));
consumeReleaseMetadataToken();

test("generated archives use the retained credential only on exact metadata reads", async () => {
  const original = globalThis.fetch;
  const marker = "synthetic-archive-qualification";
  const releaseMetadataToken = consumeReleaseMetadataToken({ SERVICE_LASSO_RELEASE_METADATA_TOKEN: marker });
  const observations = [];
  const observe = async (url, options) => {
    const u = new URL(url);
    observations.push({
      trusted: u.origin === "https://api.github.com" &&
        /^\/repos\/service-lasso\/service-lasso-cli\/releases\/tags\/[^/]+$/u.test(u.pathname),
      authorized: options?.headers?.authorization === "Bearer " + marker,
      redirectsDenied: options?.redirect === "error",
      environmentCleared: process.env.SERVICE_LASSO_RELEASE_METADATA_TOKEN === undefined,
    });
    // Stop before artifact acquisition. The ordinary archive tests cover real assets.
    return new Response("{}", { status: 401 });
  };
  try {
    for (const [stage, verify] of [
      [stageReleaseArtifact, verifyStagedArtifact],
      [stageBundledReleaseArtifact, verifyBundledStagedArtifact],
    ]) {
      const outputRoot = await createTemporaryOutputRoot();
      try {
        globalThis.fetch = original;
        const staged = await stage({ repoRoot, outputRoot, serviceIds: [] });
        globalThis.fetch = observe;
        assert.equal(observations.length, 0);
        assert.ok(!JSON.stringify(staged).includes(marker));
        await assert.rejects(verify({ repoRoot, artifactRoot: staged.artifactRoot,
          archivePath: staged.archivePath, serviceIds: [], releaseMetadataToken }));
        assert.deepEqual(observations.splice(0), [{
          trusted: true, authorized: true, redirectsDenied: true, environmentCleared: true,
        }]);
      } finally {
        await rm(outputRoot, { recursive: true, force: true });
      }
    }
  } finally {
    globalThis.fetch = original;
  }
});
