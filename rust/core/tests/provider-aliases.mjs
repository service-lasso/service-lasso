// Run the actual reference resolver on every checked-in execution provider.
// No on-disk installation or ambient runtime environment is consulted.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { join, resolve } from "node:path";
import {
  getLifecycleState,
  setLifecycleState,
  resetLifecycleState,
} from "../../../dist/runtime/lifecycle/store.js";
import { collectServiceGlobalEnv } from "../../../dist/runtime/operator/variables.js";
const providers = {
  "@node": ["NODE", "NODE_HOME"],
  "@java": ["JAVA", "JAVA_HOME"],
  "@python": ["PYTHON", "PYTHON_HOME", "PYTHONPATH"],
};
let count = 0;
try {
  for (const [id, keys] of Object.entries(providers)) {
    const manifest = JSON.parse(
      await readFile(
        new URL("../../../services/" + id + "/service.json", import.meta.url),
      ),
    );
    const serviceRoot = resolve("generated provider export trial", id);
    const extractedPath = join(serviceRoot, "payload");
    const state = getLifecycleState(id);
    state.installArtifacts.artifact = {
      extractedPath,
      command: "fixture",
      args: [],
    };
    setLifecycleState(id, state);
    const variables = collectServiceGlobalEnv({
      manifest,
      serviceRoot,
      manifestPath: join(serviceRoot, "service.json"),
    });
    assert.deepEqual(Object.keys(variables).sort(), [...keys].sort());
    for (const key of keys) {
      assert.equal(
        variables[key],
        key === keys[0] ? join(extractedPath, "fixture") : extractedPath,
      );
      count++;
    }
  }
} finally {
  resetLifecycleState();
}
assert.equal(count, 7);
console.log(JSON.stringify({ ok: true, referenceAliases: count }));
