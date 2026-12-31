// Keep the focused lane's output closed even if the original test emits raw TAP.
import { spawn } from "node:child_process";
import { fileURLToPath } from "node:url";
import { lifecycleFailureDiagnostic } from "./lifecycle-failure-diagnostics.js";

const name = "Windows request-context stop takes a fresh managed inspection before control";
export function summarizeFocusedStart(stdout, exitStatus) {
  const text = typeof stdout === "string" ? stdout : "";
  const selected = text.split(/\r?\n/u).filter(line =>
    line === `ok 1 - ${name}` || line === `not ok 1 - ${name}`);
  const ran = selected.length === 1 && /^# tests 1$/mu.test(text) && /^# skipped 0$/mu.test(text);
  const ok = ran && exitStatus === 0 && selected[0].startsWith("ok ") && /^# pass 1$/mu.test(text);
  const diagnostics = [];
  for (const line of text.split(/\r?\n/u)) {
    if (!line.startsWith('# {"kind":"lifecycle-failure"')) continue;
    try {
      const value = JSON.parse(line.slice(2));
      const events = Array.isArray(value.events) ? value.events.slice(0, 16).map(event => ({
        phase: event?.phase, status: event?.status,
        metadata: { processStartFailurePhase: event?.failurePhase },
      })) : [];
      for (const inspection of Array.isArray(value.windowsTreeInspections) ? value.windowsTreeInspections.slice(0, 16) : []) {
        events.push({ metadata: inspection });
      }
      if (value.launcherPayloadFailureBoundary) events.push({ metadata: {
        processStartFailurePhase: "launcher_payload_validation",
        launcherPayloadFailureBoundary: value.launcherPayloadFailureBoundary,
      }});
      if (diagnostics.length >= 1) continue;
      diagnostics.push(lifecycleFailureDiagnostic({
        httpStatus: value.httpStatus, apiErrorCode: value.apiErrorCode, action: "start",
        state: { runtime: { startTrace: { current: { status: value.attemptStatus, events } } } },
        error: value.deadlineExceeded ? { code: "PROCESS_CONTROL_DEADLINE_EXCEEDED" } : null,
      }));
    } catch {
      // Malformed output is never copied to the hosted log.
    }
  }
  return { ok, ran, diagnostics };
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const child = spawn(process.execPath, ["--test", "--test-name-pattern", `^${name}$`,
    fileURLToPath(new URL("./windows-filtered-lifecycle.test.js", import.meta.url))],
  { stdio: ["ignore", "pipe", "pipe"] });
  let output = "", overflow = false, failedToSpawn = false;
  child.stdout.setEncoding("utf8");
  child.stdout.on("data", chunk => {
    if (output.length + chunk.length > 2 * 1024 * 1024) overflow = true;
    else if (!overflow) output += chunk;
  });
  child.stderr.resume();
  child.on("error", () => { failedToSpawn = true; });
  const status = await new Promise(resolve => child.once("close", resolve));
  const summary = summarizeFocusedStart(overflow ? "" : output, failedToSpawn ? null : status);
  for (const diagnostic of summary.diagnostics) console.error(diagnostic);
  console.log(JSON.stringify({ focusedStart: summary.ok ? "pass" : "fail", selected: summary.ran }));
  if (!summary.ok) process.exitCode = 1;
}
