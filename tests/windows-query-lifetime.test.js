import test from "node:test";
import assert from "node:assert/strict";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import { spawnSync } from "node:child_process";

test("fixture-owned Windows command query distinguishes acknowledged live and exited child", { skip: process.platform !== "win32" }, async () => {
  const owned = await mkdtemp(path.join(tmpdir(), "lasso-query-lifetime-"));
  try {
    const compiler = path.join(process.env.WINDIR, "Microsoft.NET/Framework64/v4.0.30319/csc.exe");
    const binary = path.join(owned, "FixtureLifetime.exe");
    const build = spawnSync(compiler, ["/nologo", "/target:exe", "/main:FixtureLifetimeDriver", "/define:WINDOWS_PROCESS_INSPECTOR_TEST", `/out:${binary}`, path.resolve("src/runtime/process/windows-process-inspector.cs"), path.resolve("tests/windows-process-inspector-command-line-retry-harness.cs"), path.resolve("tests/windows-query-lifetime-harness.cs")], { timeout: 15000, windowsHide: true, encoding: "utf8" });
    assert.equal(build.status, 0, "fixture_compile_failed");
    const run = spawnSync(binary, [], { timeout: 25000, windowsHide: true, encoding: "utf8" });
    const output = typeof run.stdout === "string" ? run.stdout.trim() : "";
    const closed = /^live=(?:success|refused|empty|unobserved|partial_copy:(?:receipt_unobserved|(?:still_active_or_259|exit_query_failed):(?:same|cross|unknown)));exited=(?:success|refused|empty|unobserved|partial_copy:(?:receipt_unobserved|(?:still_active_or_259|exit_query_failed):(?:same|cross|unknown)));cleanup=(?:success|failure)$/u;
    assert.ok(closed.test(output), "fixture_closed_result_missing");
    console.log(output);
    assert.equal(run.status, 0, "fixture_observation_or_cleanup_failed");
    assert.match(output, /^live=success;.*;cleanup=success$/u, "fixture_observation_or_cleanup_failed");
  } finally {
    assert.ok(path.resolve(owned).startsWith(path.resolve(tmpdir()) + path.sep + "lasso-query-lifetime-"));
    await rm(owned, { recursive: true, force: true }).catch(() => { throw new Error("fixture_directory_cleanup_failed"); });
  }
});
