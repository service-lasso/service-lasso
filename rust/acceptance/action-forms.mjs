import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { join } from "node:path";
import {
  buildOperatorV2ActionForm,
  buildOperatorV2SetupForm,
} from "../../dist/server/operator-v2-forms.js";
const cases = [];
for (const setup of [false, true]) {
  for (const count of [0, 1, 2, 3, 8, 32, 128, 129]) {
    const entries = {},
      grants = {};
    for (let n = 0; n < count; n++) {
      const id = "job" + n;
      entries[id] = {
        ...(n % 2 ? { description: "Test " + n } : {}),
        ...(setup
          ? {
              rerun: n % 2 ? "always" : "manual",
              executable: "private-fixture",
            }
          : {
              label: "Job " + n,
              command: "private-fixture",
              payload: { required: n % 3 === 2 },
            }),
      };
      grants[id] = {
        supported: n % 3 !== 2,
        available: n % 3 === 0,
        reasonCode: [null, "dependency_blocked", "unsupported_capability"][
          n % 3
        ],
      };
    }
    cases.push({
      setup,
      manifest: {
        id: "demo",
        ...(setup ? { setup: { steps: entries } } : { actions: entries }),
      },
      grants,
    });
  }
  for (const description of ["bad\ntext", "ü".repeat(513)]) {
    const entry = { description };
    cases.push({
      setup,
      manifest: {
        id: "demo",
        ...(setup
          ? { setup: { steps: { demo: entry } } }
          : { actions: { demo: entry } }),
      },
      grants: {},
    });
  }
}
const expected = cases.map(({ manifest, setup, grants }) => {
  try {
    return setup
      ? buildOperatorV2SetupForm(
          { manifest },
          "rev",
          { setup: { steps: {} } },
          grants,
        )
      : buildOperatorV2ActionForm({ manifest }, "rev", grants);
  } catch (error) {
    assert.ok(error.code);
    return { error: error.code };
  }
});
const trial = spawnSync(join(process.argv[2], "examples", "action-forms" + (process.platform === "win32" ? ".exe" : "")), [], {
  input: JSON.stringify(cases),
  encoding: "utf8",
  env: { ...Object.fromEntries(["SystemRoot", "TEMP", "TMP"].filter(k => process.env[k]).map(k => [k, process.env[k]])), PATH: "" },
  timeout: 10000,
  maxBuffer: 4 * 1024 * 1024,
});
assert.equal(trial.status, 0);
assert.ok(!trial.stdout.includes("private-fixture"));
const actual = JSON.parse(trial.stdout);
assert.equal(actual.length, cases.length);
for (const [i, result] of expected.entries())
  assert.deepEqual(actual[i], result, "form case " + i);
console.log(
  JSON.stringify({ ok: true, referenceCases: cases.length, qualified: false }),
);
