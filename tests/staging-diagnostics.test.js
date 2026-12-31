import test from "node:test";
import assert from "node:assert/strict";
import { mkdir, writeFile, rm } from "node:fs/promises";
import path from "node:path";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import {
  diagnoseStagingCase, projectStagingDiagnostic, projectStagingReportLine,
  stagingAssertion, stagingAssertionAsync, stagingFailure, stagingStage,
} from "../scripts/staging-diagnostics.mjs";
import {
  createReleaseArchive, createTemporaryOutputRoot, verifyPlatformReleaseArchive,
} from "../scripts/release-artifact-lib.mjs";
import { stagePtyHelpers } from "../scripts/pty-helper-release.mjs";

test("SPEC-2193 DIAG-1/2 preserves the original failure and narrowest boundary", async () => {
  let messageReads = 0;
  const original = Object.defineProperty({}, "message", { get() {
    messageReads++; throw new Error("PRIVATE2193");
  } });
  const records = [];
  await assert.rejects(diagnoseStagingCase("bounded_artifact", () =>
    stagingStage("release_stage", () => stagingStage("pty_fetch", () => { throw original; })),
  record => records.push(record)), error => error === original);
  assert.equal(messageReads, 0);
  assert.deepEqual(records, [{ schema: "service-lasso.staging-failure.v1", case: "bounded_artifact",
    stage: "pty_fetch", category: "download", assertion: "none" }]);
  assert.equal(Object.isFrozen(records[0]), true);
  await assert.rejects(diagnoseStagingCase("bounded_artifact", () => { throw original; }, () => {
    throw new Error("PRIVATE2193 sink");
  }), error => error === original);
  assert.equal(messageReads, 0);
});

test("SPEC-2193 DIAG-2 reports an exact assertion without its actual or expected values", async () => {
  let original;
  try { stagingAssertion("bounded_archives", () => assert.equal("PRIVATE2193", "PRIVATE_EXPECTED")); }
  catch (error) { original = error; }
  assert.equal(original?.code, "ERR_ASSERTION");
  const record = stagingFailure("bounded_artifact", original);
  assert.equal(record.stage, "assertion");
  assert.equal(record.assertion, "bounded_archives");
  assert.equal(JSON.stringify(record).includes("PRIVATE"), false);
  const asynchronous = new Error("PRIVATE2193 async");
  await assert.rejects(stagingAssertionAsync("bounded_no_tools", () => Promise.reject(asynchronous)),
    error => error === asynchronous);
  assert.equal(stagingFailure("bounded_artifact", asynchronous).assertion, "bounded_no_tools");
  assert.deepEqual(stagingFailure("version_override", "PRIVATE2193"), {
    schema: "service-lasso.staging-failure.v1", case: "version_override",
    stage: "unknown", category: "unknown", assertion: "none",
  });
});

test("SPEC-2193 DIAG-1/3 actual helper rejects controlled HTTP and digest failures without publishing private data", async () => {
  const root = await createTemporaryOutputRoot("staging-helper-PRIVATE2193-");
  const originalFetch = globalThis.fetch;
  try {
    for (const [status, stage, category] of [
      [403, "pty_response_403", "download"],
      [404, "pty_response_404", "download"],
      [429, "pty_response_429", "download"],
      [500, "pty_response_5xx", "download"],
      [599, "pty_response_5xx", "download"],
      [401, "pty_response_other", "download"],
      [200, "pty_digest", "integrity"],
    ]) {
      let calls = 0;
      globalThis.fetch = async (_url, options) => {
        calls++;
        assert.equal(options.headers.authorization, "Bearer PRIVATE2193-token");
        return new Response("PRIVATE2193-body", { status });
      };
      const records = [];
      await assert.rejects(diagnoseStagingCase("bounded_artifact", () => stagePtyHelpers({
        artifactRoot: root, token: "PRIVATE2193-token",
      }), record => records.push(record)), error => {
        assert.equal(Object.hasOwn(error, "stage"), false);
        return error instanceof Error;
      });
      assert.equal(calls, 1);
      assert.equal(records[0].stage, stage);
      assert.equal(records[0].category, category);
      const line = "# service-lasso.staging-failure.v1 " + JSON.stringify(records[0]);
      assert.equal(projectStagingReportLine(line), line);
      assert.equal(projectStagingDiagnostic({ ...records[0], stage: "pty_response_401" }), null);
      for (const privateValue of [root, "PRIVATE2193", "http", "service-lasso-pty"])
        assert.equal(JSON.stringify(records).includes(privateValue), false);
    }
    const failure = new Error("PRIVATE2193-request");
    const records = [];
    let requests = 0;
    globalThis.fetch = async () => { requests++; throw failure; };
    await assert.rejects(diagnoseStagingCase("bounded_artifact", () => stagePtyHelpers({
      artifactRoot: root, token: "PRIVATE2193-token",
    }), record => records.push(record)), error => error === failure);
    assert.equal(requests, 1);
    assert.equal(records[0].stage, "pty_fetch");
    assert.equal(JSON.stringify(records).includes("PRIVATE2193"), false);
  } finally { globalThis.fetch = originalFetch; await rm(root, { recursive: true, force: true }); }
});

test("SPEC-2193 DIAG-1/4 rejects lookalikes, getters, private fields and unknown identifiers", () => {
  const valid = stagingFailure("bundled_artifact", null);
  const prefix = "# service-lasso.staging-failure.v1 ";
  assert.equal(projectStagingReportLine(prefix + JSON.stringify(valid)), prefix + JSON.stringify(valid));
  assert.deepEqual(projectStagingDiagnostic(Object.assign(Object.create(null), valid)), valid);
  for (const value of [
    { ...valid, path: "PRIVATE2193" }, { ...valid, url: "https://private.invalid/PRIVATE2193" },
    { ...valid, case: "PRIVATE2193" }, { ...valid, stage: "PRIVATE2193" },
    { ...valid, category: "download" }, { ...valid, assertion: "PRIVATE2193" },
    { ...valid, stage: "assertion", category: "verification", assertion: "none" },
    { ...valid, [Symbol("PRIVATE2193")]: true },
  ]) assert.equal(projectStagingDiagnostic(value), null);
  let reads = 0;
  const getter = { ...valid, get stage() { reads++; return "unknown"; } };
  assert.equal(projectStagingDiagnostic(getter), null);
  assert.equal(reads, 0);
  assert.equal(projectStagingReportLine(prefix + "PRIVATE2193"), null);
  assert.equal(projectStagingReportLine(prefix + JSON.stringify({ ...valid, private: "PRIVATE2193" })), null);
  assert.equal(projectStagingReportLine(prefix + "x".repeat(1024)), null);
  assert.equal(projectStagingReportLine("PRIVATE2193 " + prefix + JSON.stringify(valid)), null);
  assert.throws(() => stagingAssertion("PRIVATE2193", () => { throw new Error("must not run"); }),
    /Unknown staging assertion/u);
});

test("SPEC-2193 DIAG-3 genuine malformed archive retains its rejection with a closed classification", async () => {
  const root = await createTemporaryOutputRoot("staging-PRIVATE2193-");
  const artifactName = "service-lasso-malformed-staging-proof";
  const records = [];
  try {
    await mkdir(path.join(root, artifactName));
    await writeFile(path.join(root, artifactName, "release-artifact.json"), "{}");
    const archivePath = await createReleaseArchive(root, artifactName);
    await assert.rejects(diagnoseStagingCase("bounded_artifact", () =>
      stagingStage("archive_contract", () => verifyPlatformReleaseArchive({
        archivePath, artifactName, platform: "linux",
      })), record => records.push(record)), /ENOENT|operator-tools/u);
    assert.equal(records.length, 1);
    assert.equal(records[0].stage, "archive_contract");
    assert.equal(records[0].category, "integrity");
    const line = "# service-lasso.staging-failure.v1 " + JSON.stringify(records[0]);
    assert.equal(projectStagingReportLine(line), line);
    for (const privateValue of [root, archivePath, "PRIVATE2193", "http", "operator-tools"])
      assert.equal(line.includes(privateValue), false);
  } finally { await rm(root, { recursive: true, force: true }); }
});

test("SPEC-2193 DIAG-4 genuine failed Node test reaches the closed CI reporter without raw output", async () => {
  const root = await createTemporaryOutputRoot("staging-reporter-PRIVATE2193-");
  try {
    const fixture = path.join(root, "controlled.test.mjs");
    const helper = new URL("../scripts/staging-diagnostics.mjs", import.meta.url).href;
    await writeFile(fixture, `import test from "node:test";
      import { diagnoseStagingCase, stagingStage } from ${JSON.stringify(helper)};
      test("controlled staging boundary", () => diagnoseStagingCase("bounded_artifact", () =>
        stagingStage("pty_fetch", () => { throw new Error("PRIVATE2193 https://private.invalid/token"); })));
    `);
    // A nested test runner must not inherit its parent's private test IPC role.
    const fixtureEnv = { PATH: process.env.PATH, HOME: root, TMPDIR: root };
    const child = spawnSync(process.execPath, ["--test", "--test-reporter=tap", fixture], {
      env: fixtureEnv, encoding: "utf8", timeout: 10_000,
    });
    assert.equal(child.status, 1);
    assert.equal(child.stdout.includes("PRIVATE2193"), true);
    const reporter = fileURLToPath(new URL("../scripts/demo-smoke-diagnostic.mjs", import.meta.url));
    const report = spawnSync(process.execPath, [reporter, "--report"], {
      env: fixtureEnv, input: child.stdout, encoding: "utf8", timeout: 10_000,
    });
    assert.equal(report.status, 0);
    assert.match(report.stdout, /# service-lasso\.staging-failure\.v1 /u);
    assert.match(report.stdout, /"stage":"pty_fetch","category":"download"/u);
    for (const privateValue of [root, "PRIVATE2193", "http", "Error:"])
      assert.equal(report.stdout.includes(privateValue), false);
    assert.match(report.stdout, /# fail 1/u);
  } finally { await rm(root, { recursive: true, force: true }); }
});
