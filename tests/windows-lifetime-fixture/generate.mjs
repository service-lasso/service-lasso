import { createHash } from "node:crypto";
import { readFile, writeFile, copyFile, mkdir } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";

function replaceOnce(source, before, after) {
  const position = source.indexOf(before);
  if (position < 0 || source.indexOf(before, position + before.length) !== -1) throw new Error("fixture_source_anchor_mismatch");
  return source.slice(0, position) + after + source.slice(position + before.length);
}

export function generateBootstrap(source) {
  source = replaceOnce(source, "#include <stdlib.h>\n", "#include <stdlib.h>\n#include \"bootstrap-observer.h\"\n");
  source = replaceOnce(source, "  control->originalChild = processInformation;\n", "  control->originalChild = processInformation;\n  if (created) FixtureBootstrapObserve(processInformation.hProcess);\n");
  source = replaceOnce(source, "  return RunBootstrapInvocation(&invocation);\n", "  FixtureBootstrapStart();\n  int result = RunBootstrapInvocation(&invocation);\n  FixtureBootstrapFinish();\n  return result;\n");
  return source;
}

export function generateInspector(source) {
  source = replaceOnce(source, "    public static int Main(string[] args)\n", "    private static int FixtureOriginalMain(string[] args)\n");
  source = replaceOnce(source, "        try\n        {\n            EvidenceStage(21);", "        FileTime creationTime = new FileTime();\n        try\n        {\n            EvidenceStage(21);");
  source = replaceOnce(source, "            FileTime creationTime;\n", "");
  const before = "        catch (InvalidOperationException)\n        {\n            if (IsConfirmedExited(processHandle))\n            {\n                commandPartialCopyReceipt = null;\n                return null;\n            }\n            throw;\n        }";
  const after = before.replace("            throw;", "            if (failureExitCode == 138 && commandPartialCopyReceipt != null) FixtureInspectorObserve(processHandle, creationTime);\n            throw;");
  return replaceOnce(source, before, after);
}

async function checkedSource(root, provenancePath) {
  const provenance = JSON.parse(await readFile(path.join(root, provenancePath), "utf8"));
  const bytes = await readFile(path.join(root, provenance.source.path));
  if (createHash("sha256").update(bytes).digest("hex") !== provenance.source.sha256) throw new Error("fixture_source_provenance_mismatch");
  return bytes.toString("utf8");
}

async function main(outputDirectory) {
  if (!outputDirectory || !path.isAbsolute(outputDirectory)) throw new Error("fixture_output_directory_required");
  const here = path.dirname(fileURLToPath(import.meta.url));
  const root = path.resolve(here, "../..");
  const [bootstrap, inspector] = await Promise.all([
    checkedSource(root, "src/runtime/execution/windows-managed-launcher-native.provenance.json"),
    checkedSource(root, "src/runtime/process/windows-process-inspector.provenance.json"),
  ]);
  await mkdir(outputDirectory, { recursive: true });
  await Promise.all([
    writeFile(path.join(outputDirectory, "bootstrap.c"), generateBootstrap(bootstrap), { flag: "wx" }),
    writeFile(path.join(outputDirectory, "inspector.cs"), generateInspector(inspector), { flag: "wx" }),
    ...["frame.h", "bootstrap-observer.h", "frame.cs", "inspector-observer.cs", "inspector-entry.cs"].map(name => copyFile(path.join(here, name), path.join(outputDirectory, name), 1)),
  ]);
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main(process.argv[2]).catch(() => { console.error("fixture_generation_failed"); process.exitCode = 1; });
}
