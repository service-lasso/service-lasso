import test from "node:test";
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { mkdir, mkdtemp, readFile, rm, symlink, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import * as tar from "tar";
import { installCatalogOperator } from "../scripts/release-artifact-lib.mjs";

const source = fileURLToPath(new URL("../", import.meta.url));
const digest = bytes => createHash("sha256").update(bytes).digest("hex");

// Exercise real discovery, resolution, checksum and cold/warm installation.
// Replace only network I/O. Metadata requires the synthetic option twice.
for (const scoped of [true, false]) {
  test(`repeat catalog verification preserves ${scoped ? "scoped" : "anonymous"} metadata access`, async t => {
    const root = await mkdtemp(join(tmpdir(), "catalog-repeat-"));
    t.after(() => rm(root, { recursive: true, force: true }));
    const service = join(root, "services", "@cli");
    await mkdir(service, { recursive: true });
    await symlink(join(source, "dist"), join(root, "dist"), "junction");
    await writeFile(join(root, "fixture"), "inert test program", { mode: 0o700 });
    const chunks = [];
    for await (const chunk of tar.c({ cwd: root, gzip: true }, ["fixture"])) chunks.push(chunk);
    const bytes = Buffer.concat(chunks);
    const manifest = JSON.parse(await readFile(join(source, "services", "@cli", "service.json")));
    const { repo, tag } = manifest.artifact.source;
    const assetName = "fixture.tar.gz";
    const url = `https://github.com/${repo}/releases/download/${tag}/`;
    const sha256 = digest(bytes);
    manifest.artifact.platforms = {
      [`${process.platform}-${process.arch}`]: {
        assetName, archiveType: "tar.gz", command: "./fixture", args: [],
        assetUrl: url + assetName, sha256, checksum: { algorithm: "sha256", assetName: "SHA256SUMS.txt" },
      },
    };
    await writeFile(join(service, "service.json"), JSON.stringify(manifest));
    const token = scoped ? "synthetic-staging-fixture" : undefined;
    const seen = [];
    const prior = new Map(["GITHUB_TOKEN", "GH_TOKEN"].map(k => [k, process.env[k]]));
    for (const key of prior.keys()) delete process.env[key];
    t.after(() => {
      for (const [key, value] of prior) {
        if (value === undefined) delete process.env[key];
        else process.env[key] = value;
      }
    });
    t.mock.method(globalThis, "fetch", async (target, options) => {
      const auth = new Headers(options.headers).get("authorization");
      if (target === `https://api.github.com/repos/${repo}/releases/tags/${tag}`) {
        seen.push("metadata");
        if (scoped && !auth) return new Response(null, { status: 403, headers: { "x-ratelimit-remaining": "0" } });
        assert.equal(auth, scoped ? `Bearer ${token}` : null);
        if (scoped) assert.equal(options.redirect, "error");
        return Response.json({ tag_name: tag, assets: [assetName, "SHA256SUMS.txt"].map(name => ({
          name, browser_download_url: url + name,
        })) });
      }
      assert.equal(auth, null);
      if (target === url + "SHA256SUMS.txt") return new Response(`${sha256}  ${assetName}\n`);
      assert.equal(target, url + assetName);
      seen.push("archive");
      return new Response(bytes);
    });
    const result = await installCatalogOperator({ artifactRoot: root, id: "@cli", releaseMetadataToken: token });
    assert.equal(result.reused, true);
    assert.equal(result.artifact.checksum.actual, sha256);
    assert.deepEqual(seen, ["metadata", "archive", "metadata"]);
    assert.ok(!JSON.stringify(result).includes("synthetic-staging-fixture"));
  });
}
