import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { join } from "node:path";
import { diffConfigContents } from "../../dist/server/operator-v2-config-history.js";
const cases = [];
const encode = (v) => JSON.stringify(v, null, 2) + "\n";
for (let n = 0; n < 30; n++) {
  const before = {
    id: "demo",
    name: "Before",
    entries: Array.from({ length: n }, (_, i) => i % 4),
  };
  const after = {
    ...before,
    entries: [...before.entries].reverse(),
    enabled: n % 2 === 0,
  };
  cases.push([encode(before), encode(after)], [encode(before), encode(before)]);
}
for (const value of [
  "a".repeat(4097),
  "ü".repeat(4097),
  Array(403).fill(1),
  Array(2004).fill(1),
  "SERVICE_LASSO_FAKE_SECRET_SENTINEL_PROBE_DO_NOT_USE",
])
  cases.push([encode({ name: value }), encode({ name: "changed" })]);
cases.push([
  encode({ password: "test-only" }),
  encode({ password: "different" }),
]);
const privateData = {
  id: "demo",
  env: { SOME_VALUE: "private-marker" },
  args: ["private-marker"],
  executable: "/private-marker/bin",
  config: { template: "private-marker" },
  description: "C:\\private-marker\\source",
};
const input = [
  ...cases,
  [
    encode(privateData),
    encode({ ...privateData, env: { SOME_VALUE: "second-marker" } }),
  ],
];
const trial = spawnSync(join(process.argv[2], "examples", "history-diff"), [], {
  input: JSON.stringify(input),
  encoding: "utf8",
  env: { PATH: "" },
  timeout: 20000,
  maxBuffer: 4 * 1024 * 1024,
});
assert.equal(trial.status, 0);
assert.ok(
  !/private-marker|second-marker|test-only|FAKE_SECRET_SENTINEL/.test(
    trial.stdout,
  ),
);
const actual = JSON.parse(trial.stdout);
assert.equal(actual.length, input.length);
for (const [i, [a, b]] of cases.entries())
  assert.deepEqual(actual[i], diffConfigContents(a, b), "history diff " + i);
assert.deepEqual(actual.at(-1).summary, { added: 0, removed: 0 });
console.log(
  JSON.stringify({
    ok: true,
    referenceCases: cases.length,
    wholeSubtree: true,
    qualified: false,
  }),
);
