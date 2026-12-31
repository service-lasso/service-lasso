// Generated documents only. The unchanged reference owns the expected schema.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { join } from "node:path";
import {
  buildOperatorV2ConfigForm,
  operatorV2ConfigScalarSelectors,
} from "../../dist/server/operator-v2-forms.js";
import {
  applyConfigPatchOperations,
  parseConfigPatchPreviewBody,
} from "../../dist/server/operator-v2-config-patch.js";
const cases = [],
  manifest = {
    id: "test",
    enabled: false,
    monitoring: { enabled: true },
    env: { PRIVATE: "fixture-only" },
    updates: { track: "stable" },
  };
function add(operations, overrides = {}, doc = manifest) {
  cases.push({
    manifest: doc,
    edit: cases.length % 2 === 0,
    body: { expectedRevision: "rev", operations, ...overrides },
  });
}
for (const [selector, { type, constraints: c }] of Object.entries(
  operatorV2ConfigScalarSelectors,
)) {
  const samples = {
    boolean: [true, false, 1, "true"],
    integer: [c.minimum, c.minimum - 1, 1.5, 2 ** 53 - 1, 2 ** 53, "0"],
    string: [
      "",
      " ",
      "a",
      "ü".repeat(2048),
      "ü".repeat(2049),
      "test\n",
      "x\u2028y",
      "\ufeff",
    ],
    enum: [...(c.values ?? []), "bad", false],
  }[type];
  for (const value of [...samples, null, {}, []])
    add([{ op: "set", selector, value }]);
  const unset = { op: "unset", selector };
  add([unset]);
  add([unset, unset]);
  add([{ ...unset, value: null }]);
  add([{ op: "add_entry", selector }]);
}
const valid = [{ op: "set", selector: "enabled", value: true }];
for (const ops of [
  [],
  null,
  {},
  [null],
  Array(129).fill(valid[0]),
  [{ op: "unset", selector: "env" }],
  [{ op: "set", selector: "config.files", value: "x" }],
])
  add(ops);
for (const overrides of [
  { extra: true },
  { expectedRevision: null },
  { expectedRevision: "" },
  { expectedRevision: "a".repeat(201) },
])
  add(valid, overrides);
add(
  [{ op: "set", selector: "monitoring.enabled", value: true }],
  {},
  { id: "test", monitoring: "bad" },
);
const expected = cases.map(({ manifest, edit, body }) => {
  const form = buildOperatorV2ConfigForm({ manifest }, "rev", "epoch", edit);
  assert.ok(!JSON.stringify(form).includes("fixture-only"));
  let result;
  try {
    result = {
      manifest: JSON.parse(
        applyConfigPatchOperations(
          JSON.stringify(manifest),
          parseConfigPatchPreviewBody(body).operations,
        ),
      ),
    };
  } catch (e) {
    assert.ok(e.code);
    result = { error: e.code };
  }
  return { form, result };
});
const trial = spawnSync(join(process.argv[2], "examples", "config-patch"), [], {
  input: JSON.stringify(cases),
  encoding: "utf8",
  env: { PATH: "" },
  maxBuffer: 8 * 1024 * 1024,
  timeout: 15000,
});
assert.equal(trial.status, 0);
const actual = JSON.parse(trial.stdout);
assert.equal(actual.length, cases.length);
for (let i = 0; i < cases.length; i++)
  assert.deepEqual(actual[i], expected[i], "generated scalar case " + i);
console.log(
  JSON.stringify({
    ok: true,
    cases: cases.length,
    accepted: actual.filter((x) => x.result.manifest).length,
    qualified: false,
  }),
);
