import { once } from "node:events";

// Closed diagnostic only; the caller retains the original outcome and errors.
export function classifyHardCrashExit(outcome) {
  if (!outcome || typeof outcome !== "object") return "unavailable";
  if (outcome.kind === "timeout") return "timeout";
  if (outcome.kind !== "exit") return "unavailable";
  if (outcome.code === null && typeof outcome.signal === "string" && outcome.signal) return "signal";
  if (Number.isInteger(outcome.code) && outcome.signal === null) {
    return outcome.code === 86 ? "expected-exit" : "other-exit";
  }
  return "unavailable";
}

export async function observeHardCrashChildExit(child, timeoutMs = 120_000) {
  if (child.exitCode !== null || child.signalCode !== null) {
    return { kind: "exit", code: child.exitCode, signal: child.signalCode };
  }
  const controller = new AbortController();
  let timer;
  try {
    return await Promise.race([
      once(child, "exit", { signal: controller.signal }).then(([code, signal]) => ({ kind: "exit", code, signal })),
      new Promise((resolve) => {
        timer = setTimeout(() => resolve({ kind: "timeout" }), timeoutMs);
      }),
    ]);
  } finally {
    clearTimeout(timer);
    controller.abort();
  }
}

export async function observeHardCrashChildExitWithDiagnostic(child, fixture, timeoutMs = 120_000, observe = observeHardCrashChildExit) {
  try {
    const outcome = await observe(child, timeoutMs);
    fixture.crashExitObservation = classifyHardCrashExit(outcome);
    return outcome;
  } catch (error) {
    fixture.crashExitObservation = "observer-failed";
    throw error;
  }
}

// Shared formal/recovered caller boundary. Tests inject the exact caller close
// failure here; the stage is fixed rather than supplied by a raw exception.
export async function stopHardCrashDirectChild(child) {
  if (!child) return;
  const closed = child.fixtureClose;
  if (!closed) throw new Error("Fixture child close custody is missing.");
  if (child.exitCode === null && child.signalCode === null) child.kill("SIGTERM");
  if (!(await Promise.race([closed.then(() => true), new Promise((resolve) => setTimeout(() => resolve(false), 5_000))]))) {
    if (child.exitCode === null && child.signalCode === null) child.kill("SIGKILL");
    if (!(await Promise.race([closed.then(() => true), new Promise((resolve) => setTimeout(() => resolve(false), 5_000))]))) {
      throw new Error("Fixture child close remains unresolved.");
    }
  }
}

export async function settleHardCrashDirectChild(child, failures, close = stopHardCrashDirectChild) {
  try { await close(child); }
  catch (error) { failures.push({ stage: "direct_child", error }); }
}
