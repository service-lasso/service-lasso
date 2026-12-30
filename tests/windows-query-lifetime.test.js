import test from "node:test";
import assert from "node:assert/strict";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import { execFileSync } from "node:child_process";

test("fixture-owned Windows command query distinguishes acknowledged live and exited child", { skip: process.platform !== "win32" }, async () => {
  const owned = await mkdtemp(path.join(tmpdir(), "lasso-query-lifetime-"));
  try {
    const compiler = path.join(process.env.WINDIR, "Microsoft.NET/Framework64/v4.0.30319/csc.exe");
    const binary = path.join(owned, "FixtureLifetime.exe");
    execFileSync(compiler, ["/nologo", "/target:exe", "/main:FixtureLifetimeDriver", "/define:WINDOWS_PROCESS_INSPECTOR_TEST", `/out:${binary}`, path.resolve("src/runtime/process/windows-process-inspector.cs"), path.resolve("tests/windows-process-inspector-command-line-retry-harness.cs"), path.resolve("tests/windows-query-lifetime-harness.cs")], { timeout: 15000, windowsHide: true });
    const result = execFileSync(binary, [], { timeout: 15000, windowsHide: true, encoding: "utf8" });
    assert.match(result.trim(), /^live=success;exited=(?:success|refused|partial_copy)$/u);
  } finally {
    assert.ok(path.resolve(owned).startsWith(path.resolve(tmpdir()) + path.sep + "lasso-query-lifetime-"));
    await rm(owned, { recursive: true, force: true });
  }
});
