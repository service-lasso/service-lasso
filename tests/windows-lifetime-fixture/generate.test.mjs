import test from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { generateBootstrap, generateInspector } from "./generate.mjs";

test("fixture generation requires each exact original hook anchor", async () => {
  const bootstrap = await readFile("src/runtime/execution/windows-managed-launcher-native-bootstrap.c", "utf8");
  const inspector = await readFile("src/runtime/process/windows-process-inspector.cs", "utf8");
  const generatedBootstrap = generateBootstrap(bootstrap), generatedInspector = generateInspector(inspector);
  assert.match(generatedBootstrap, /if \(created && fixtureListOkay\) FixtureBootstrapObserve\(processInformation\.hProcess\)/u);
  assert.match(generatedInspector, /failureExitCode == 138 && commandPartialCopyReceipt != null/u);
  assert.throws(() => generateBootstrap(bootstrap.replace("  control->originalChild = processInformation;\n", "")), /fixture_source_anchor_mismatch/u);
  assert.throws(() => generateInspector(inspector.replace("    public static int Main(string[] args)\n", "")), /fixture_source_anchor_mismatch/u);
});
