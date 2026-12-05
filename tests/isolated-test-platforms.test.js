import assert from "node:assert/strict";
import test from "node:test";
import { selectIsolatedTestFiles } from "../scripts/isolated-test-platforms.mjs";

const custody = [
  "tests/private-first-custody-v3.test.js",
  "tests/packaged-admin-lifecycle-first-custody-execution.test.js",
  "tests/hard-crash-fixture-custody.test.js",
];
const runtime = [
  "tests/api-spine.test.js",
  "tests/operator-v2-logs.test.js",
  "tests/operator-data.test.js",
  "tests/setup-status-contract.test.js",
];
const files = [...custody, ...runtime];

test("native custody remains selected on Linux and Windows", () => {
  for (const platform of ["linux", "win32"]) {
    assert.deepEqual(selectIsolatedTestFiles(files, platform), { selected: files, excluded: [] });
  }
});

test("macOS only excludes native custody qualification and records why", () => {
  const { selected, excluded } = selectIsolatedTestFiles(files, "darwin");
  assert.deepEqual(selected, runtime);
  assert.deepEqual(excluded.map(({ file }) => file), custody);
  assert.ok(excluded.every(({ reason }) => reason.includes("Linux or Windows")));
});
