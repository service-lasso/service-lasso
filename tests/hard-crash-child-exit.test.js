import test from "node:test";
import assert from "node:assert/strict";
import { execFile } from "node:child_process";
import { promisify } from "node:util";
import { classifyHardCrashExit, observeHardCrashChildExitWithDiagnostic } from "./hard-crash-child-exit.js";

const execute = promisify(execFile);
const helper = new URL("./hard-crash-child-exit.js", import.meta.url).href;

test("hard-crash exit observation is closed and preserves original outcomes and errors", async () => {
  const cases = [
    [{ kind: "exit", code: 86, signal: null }, "expected-exit"],
    [{ kind: "exit", code: 1, signal: null }, "other-exit"],
    [{ kind: "exit", code: null, signal: "PRIVATE" }, "signal"],
    [{ kind: "timeout" }, "timeout"],
    [{ kind: "exit", code: 86, signal: "PRIVATE" }, "unavailable"],
    [null, "unavailable"],
  ];
  for (const [outcome, expected] of cases) {
    const fixture = {};
    assert.equal(classifyHardCrashExit(outcome), expected);
    assert.equal(await observeHardCrashChildExitWithDiagnostic(null, fixture, 13, async (_child, timeout) => {
      assert.equal(timeout, 13); return outcome;
    }), outcome);
    assert.equal(fixture.crashExitObservation, expected);
  }
  const fixture = {};
  const original = new Error("PRIVATE");
  await assert.rejects(observeHardCrashChildExitWithDiagnostic(null, fixture, 13, async () => { throw original; }), error => error === original);
  assert.equal(fixture.crashExitObservation, "observer-failed");
});

test("hard-crash exit releases the default two-minute timer and Node exits naturally", async () => {
  const source = `
    import { spawn } from "node:child_process";
    import { observeHardCrashChildExitWithDiagnostic } from ${JSON.stringify(helper)};
    const child = spawn(process.execPath, ["-e", "process.exit(86)"], { stdio: "ignore" });
    const fixture = {};
    const result = await observeHardCrashChildExitWithDiagnostic(child, fixture);
    if (result.kind !== "exit" || result.code !== 86) throw new Error("Unexpected crash outcome");
    if (fixture.crashExitObservation !== "expected-exit") throw new Error("Wrong diagnostic");
    if (child.listenerCount("exit") !== 0 || child.listenerCount("error") !== 0) throw new Error("Retained observer");
    console.log("natural-exit");
  `;
  const result = await execute(process.execPath, ["--input-type=module", "-e", source], { timeout: 4_000 });
  assert.equal(result.stdout.trim(), "natural-exit");
});

test("hard-crash timeout removes its observer while leaving child termination to the caller", async () => {
  const source = `
    import { spawn } from "node:child_process";
    import { once } from "node:events";
    import { observeHardCrashChildExitWithDiagnostic } from ${JSON.stringify(helper)};
    const child = spawn(process.execPath, ["-e", "setInterval(() => {}, 1000)"], { stdio: "ignore" });
    const fixture = {};
    try {
      const result = await observeHardCrashChildExitWithDiagnostic(child, fixture, 40);
      if (result.kind !== "timeout" || child.exitCode !== null || child.signalCode !== null) throw new Error("Changed timeout semantics");
      if (fixture.crashExitObservation !== "timeout") throw new Error("Wrong diagnostic");
      if (child.listenerCount("exit") !== 0 || child.listenerCount("error") !== 0) throw new Error("Retained observer");
    } finally {
      const exit = once(child, "exit");
      child.kill();
      await exit;
    }
    console.log("caller-cleanup");
  `;
  const result = await execute(process.execPath, ["--input-type=module", "-e", source], { timeout: 4_000 });
  assert.equal(result.stdout.trim(), "caller-cleanup");
});
