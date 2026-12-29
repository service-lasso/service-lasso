import test from "node:test";
import assert from "node:assert/strict";
import { summarizeFocusedStart } from "./windows-focused-start-runner.mjs";

const name = "Windows request-context stop takes a fresh managed inspection before control";
test("focused proof requires one actual passing selection and never forwards raw TAP", () => {
  const pass = `ok 1 - ${name}\n# tests 1\n# pass 1\n# skipped 0\n`;
  assert.equal(summarizeFocusedStart(pass, 0).ok, true);
  assert.equal(summarizeFocusedStart("# tests 0\n# pass 0\n# skipped 0\n", 0).ok, false);
  assert.equal(summarizeFocusedStart(pass.replace("# skipped 0", "# skipped 1"), 0).ok, false);
  const failure = `not ok 1 - ${name}\n# tests 1\n# pass 0\n# skipped 0\n# secret-path PRIVATE\n# {"kind":"lifecycle-failure","httpStatus":409,"attemptStatus":"failed","events":[],"apiErrorCode":"secret-path"}\n`;
  const result = summarizeFocusedStart(failure, 1);
  assert.equal(result.ran, true);
  assert.equal(result.ok, false);
  assert.equal(result.diagnostics.length, 1);
  assert.doesNotMatch(JSON.stringify(result), /secret-path|PRIVATE/u);
});
