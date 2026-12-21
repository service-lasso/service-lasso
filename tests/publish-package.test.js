import test from "node:test";
import { spawn } from "node:child_process";
import assert from "node:assert/strict";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { readFile, rm, mkdtemp, writeFile, mkdir, copyFile } from "node:fs/promises";
import {
  createTemporaryOutputRoot,
  stagePublishedPackage,
  verifyOrdinaryPackedPayload,
} from "../scripts/publish-package-lib.mjs";
import os from "node:os";
import { runCommand, runNpmCommand } from "../scripts/release-artifact-lib.mjs";

const repoRoot = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  "..",
);

test("publishable core package can be staged and consumed by a temp project", async () => {
  const outputRoot = await createTemporaryOutputRoot("service-lasso-package-");
  const consumerRoot = await mkdtemp(path.join(os.tmpdir(), "npm-catalog-test-"));

  try {
    const staged = await stagePublishedPackage({
      repoRoot,
      outputRoot,
      releaseMetadataToken: "test-release-metadata-token",
    });

    assert.match(staged.artifactName, /^service-lasso-package-[0-9A-Za-z.-]+$/);
    assert.equal(staged.manifest.packageName, "@service-lasso/service-lasso");
    assert.equal(staged.manifest.artifactKind, "bounded-npm-publish-payload");
    assert.equal(staged.manifest.registry, "https://registry.npmjs.org");

    const stagedPackageJson = JSON.parse(
      await readFile(path.join(staged.artifactRoot, "package.json"), "utf8"),
    );
    assert.equal(
      stagedPackageJson.publishConfig.registry,
      "https://registry.npmjs.org",
    );
    assert.equal(stagedPackageJson.publishConfig.access, "public");
    assert.ok(stagedPackageJson.files.includes("sbom.cdx.json"));
    assert.ok(!stagedPackageJson.files.includes("operator-tools"));
    assert.ok(stagedPackageJson.files.includes("services/@cli/service.json"));
    assert.ok(stagedPackageJson.files.includes("services/@tui/service.json"));
    assert.equal(staged.manifest.operatorToolsManifest, undefined);
    assert.equal(staged.manifest.operatorCatalog, "services");

    const sbom = JSON.parse(
      await readFile(path.join(staged.artifactRoot, "sbom.cdx.json"), "utf8"),
    );
    assert.equal(sbom.bomFormat, "CycloneDX");
    assert.equal(sbom.specVersion, "1.6");
    assert.equal(sbom.metadata.component.name, "@service-lasso/service-lasso");
    assert.equal(sbom.metadata.component.version, stagedPackageJson.version);
    assert.ok(sbom.components.length > 0);

    const measured = await verifyOrdinaryPackedPayload({ repoRoot, packageArchivePath: staged.packageArchivePath });
    assert.equal(measured.catalogEntries, 2);
    assert.ok(measured.packedBytes < 20 * 1024 * 1024);
    await writeFile(path.join(consumerRoot, "package.json"), JSON.stringify({ private: true, type: "module" }));
    await runNpmCommand(["install", "--no-audit", "--no-fund", staged.packageArchivePath], { cwd: consumerRoot });
    const executable = path.join(consumerRoot, "node_modules", "@service-lasso", "service-lasso", "cli.js");
    const version = await runCommand(process.execPath, [executable, "--version"], { cwd: consumerRoot });
    assert.equal(version.stdout.trim(), stagedPackageJson.version);
    for (const id of ["@cli", "@tui"]) {
      assert.deepEqual(await readFile(path.join(consumerRoot, "node_modules", "@service-lasso", "service-lasso", "services", id, "service.json")), await readFile(path.join(repoRoot, "services", id, "service.json")));
    }
    const env = { ...process.env,
      SERVICE_LASSO_INSTANCE_REGISTRY_PATH: path.join(consumerRoot, "instances.json"),
      SERVICE_LASSO_HOST_PORT_REGISTRY_PATH: path.join(consumerRoot, "ports.json"),
    };
    delete env.SERVICE_LASSO_SERVICES_ROOT;
    delete env.SERVICE_LASSO_WORKSPACE_ROOT;
    const run = args => runCommand(process.execPath, [executable, ...args], { cwd: consumerRoot, env, timeout: 30_000 });
    await run(["--help"]);
    await assert.rejects(run(["tui", "--help=true"]));
    await assert.rejects(readFile(path.join(consumerRoot, "services/@cli/service.json")), { code: "ENOENT" });
    const customRoot = path.join(consumerRoot, "custom");
    await assert.rejects(run(["start", "--services-root", customRoot]), /servicesRoot does not exist/);
    await assert.rejects(readFile(path.join(customRoot, "@cli/service.json")), { code: "ENOENT" });
    env.SERVICE_LASSO_SERVICES_ROOT = customRoot;
    await assert.rejects(run(["start"]), /servicesRoot does not exist/);
    delete env.SERVICE_LASSO_SERVICES_ROOT;
    await assert.rejects(readFile(path.join(consumerRoot, "services/@cli/service.json")), { code: "ENOENT" });
    const children = [];
    async function start(action) {
      const child = spawn(process.execPath, [executable, action, "--port-policy", "automatic"], { cwd: consumerRoot, env, stdio: ["ignore", "pipe", "pipe"] });
      const closed = new Promise(resolve => child.once("close", resolve));
      children.push({ child, closed });
      return await new Promise((resolve, reject) => {
        let output = "";
        const timeout = setTimeout(() => reject(new Error("installed lifecycle startup timeout")), 30_000);
        const fail = code => { clearTimeout(timeout); reject(new Error(`installed lifecycle exited ${code} before readiness`)); };
        child.once("exit", fail);
        child.once("error", reject);
        child.stderr.resume();
        child.stdout.on("data", chunk => {
          output = (output + chunk).slice(-4096);
          const match = /- api: (http:\/\/[^\s]+)/.exec(output);
          if (match) { clearTimeout(timeout); child.removeListener("exit", fail); resolve(match[1]); }
        });
      });
    }
    try {
      const origin = await start("start");
      const health = await (await fetch(origin + "/api/health")).json();
      assert.equal(health.api.version, stagedPackageJson.version);
      for (const id of ["@cli", "@tui"]) {
        assert.deepEqual(await readFile(path.join(consumerRoot, "services", id, "service.json")), await readFile(path.join(repoRoot, "services", id, "service.json")));
        await assert.rejects(readFile(path.join(consumerRoot, "services", id, ".state", "install.json")), { code: "ENOENT" });
      }
      const restarted = await start("restart");
      assert.equal((await fetch(restarted + "/api/health")).ok, true);
      await run(["stop"]);
      await mkdir(path.join(consumerRoot, "services", "@archive"), { recursive: true });
      await copyFile(path.join(repoRoot, "services", "@archive", "service.json"), path.join(consumerRoot, "services", "@archive", "service.json"));
      await assert.rejects(run(["start"]), /Baseline bootstrap requires service/);
    } finally {
      for (const { child, closed } of children) {
        child.kill("SIGTERM");
        const force = setTimeout(() => child.kill("SIGKILL"), 5000);
        let deadline;
        try {
          await Promise.race([closed, new Promise((_, reject) => { deadline = setTimeout(() => reject(new Error("installed lifecycle child failed to close")), 10_000); })]);
        } finally { clearTimeout(force); clearTimeout(deadline); }
      }
    }
  } finally {
    await rm(outputRoot, { recursive: true, force: true });
    await rm(consumerRoot, { recursive: true, force: true });
  }
});
