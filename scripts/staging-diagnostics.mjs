// Observational metadata only. Categories identify the boundary, not a guessed
// underlying cause. Original failures and raw test logs stay private.
const schema = "service-lasso.staging-failure.v1";
const cases = new Set(["bounded_artifact", "bundled_artifact", "version_override"]);
const stages = new Map(Object.entries({
  release_build: "staging", release_files: "staging", release_dependencies: "staging",
  operator_catalog: "integrity", operator_acquisition: "download",
  pty_response_403: "download", pty_response_404: "download", pty_response_429: "download",
  pty_response_5xx: "download", pty_response_other: "download",
  pty_fetch: "download", pty_body: "download", pty_digest: "integrity",
  pty_write: "staging", pty_manifest: "staging", release_manifest: "staging",
  release_sbom: "staging", archive_create: "staging", archive_sbom: "staging",
  archive_unpack: "integrity", archive_contract: "integrity",
  native_install: "staging", native_reuse: "staging", native_execution: "verification",
  runtime_boot: "boot", runtime_health: "verification", runtime_close: "boot",
  catalog_discovery: "verification", bundled_discovery: "verification", package_stage: "staging", package_pack: "staging",
  package_contract: "integrity", release_stage: "staging",
  bounded_verification: "verification", bundled_verification: "verification",
  assertion: "verification", unknown: "unknown",
}));
const assertions = new Set([
  "bounded_root_name", "bounded_runtime_entry", "bounded_core_entry", "bounded_no_tools",
  "bounded_catalog_copy", "bounded_no_state", "bounded_archives", "bounded_sbom_count",
  "bounded_sbom_file", "bounded_sbom_hash", "bounded_verified_name", "bounded_verified_clients",
  "bounded_verified_platforms", "bundled_no_tools", "bundled_no_manifest_tools",
  "bundled_versions_count", "bundled_reused_digests", "version_artifact_name",
  "version_artifact_version", "version_artifact_source", "version_package_name",
  "version_package_version", "version_package_source", "version_package_json",
  "archive_present", "archive_manifest_present", "archive_runtime_entry", "archive_core_entry",
  "archive_core_cli", "client_present", "client_first_ok", "client_checksum",
  "client_archive_pin", "client_reuse_ok", "client_reuse_identity", "client_command_within_root",
  "client_version_matches", "bundled_manifest_kind", "bundled_versions_complete", "runtime_health_version",
]);
const observations = new WeakMap();
const integrityAssertions = new Set([
  "client_checksum", "client_archive_pin", "client_reuse_identity", "client_command_within_root",
]);
const categoryFor = (stage, assertion) => stage === "assertion" && integrityAssertions.has(assertion)
  ? "integrity" : stages.get(stage);

function tag(error, stage, assertion = "none") {
  if (error !== null && (typeof error === "object" || typeof error === "function")
      && !observations.has(error)) observations.set(error, { stage, assertion });
  return error;
}

export async function stagingStage(stage, operation) {
  if (!stages.has(stage) || stage === "assertion") throw new TypeError("Unknown staging boundary.");
  try { return await operation(); }
  catch (error) { throw tag(error, stage); }
}

export function stagingBoundaryFailure(stage, error) {
  if (!stages.has(stage) || stage === "assertion") throw new TypeError("Unknown staging boundary.");
  return tag(error, stage);
}

export function stagingAssertion(assertion, operation) {
  if (!assertions.has(assertion)) throw new TypeError("Unknown staging assertion.");
  try { return operation(); }
  catch (error) { throw tag(error, "assertion", assertion); }
}

export function stagingViolation(assertion, error) {
  if (!assertions.has(assertion)) throw new TypeError("Unknown staging assertion.");
  return tag(error, "assertion", assertion);
}

export async function stagingAssertionAsync(assertion, operation) {
  if (!assertions.has(assertion)) throw new TypeError("Unknown staging assertion.");
  try { return await operation(); }
  catch (error) { throw tag(error, "assertion", assertion); }
}

export function stagingFailure(caseId, error) {
  if (!cases.has(caseId)) throw new TypeError("Unknown staging case.");
  const observed = error !== null && (typeof error === "object" || typeof error === "function")
    ? observations.get(error) : undefined;
  const { stage = "unknown", assertion = "none" } = observed ?? {};
  return Object.freeze({ schema, case: caseId, stage, category: categoryFor(stage, assertion), assertion });
}

export async function diagnoseStagingCase(caseId, operation, emit = record => {
  process.stderr.write(`${schema} ${JSON.stringify(record)}\n`);
}) {
  if (!cases.has(caseId)) throw new TypeError("Unknown staging case.");
  try { return await operation(); }
  catch (error) {
    // A diagnostic sink failure must never replace the original test failure.
    try { emit(stagingFailure(caseId, error)); } catch {}
    throw error;
  }
}

export function projectStagingDiagnostic(value) {
  try {
    if (value === null || typeof value !== "object"
        || ![Object.prototype, null].includes(Object.getPrototypeOf(value))) return null;
    const fields = Object.getOwnPropertyDescriptors(value);
    const keys = ["schema", "case", "stage", "category", "assertion"];
    if (Reflect.ownKeys(fields).length !== keys.length
        || !keys.every(key => Object.hasOwn(fields, key) && Object.hasOwn(fields[key], "value"))) return null;
    const result = Object.fromEntries(keys.map(key => [key, fields[key].value]));
    if (result.schema !== schema || !cases.has(result.case) || !stages.has(result.stage)
        || result.category !== categoryFor(result.stage, result.assertion)
        || (result.stage === "assertion" ? !assertions.has(result.assertion) : result.assertion !== "none")) return null;
    return result;
  } catch { return null; }
}

export function projectStagingReportLine(line) {
  const prefix = `# ${schema} `;
  if (typeof line !== "string" || line.length > 1024 || !line.startsWith(prefix)) return null;
  try {
    const result = projectStagingDiagnostic(JSON.parse(line.slice(prefix.length)));
    return result ? prefix + JSON.stringify(result) : null;
  } catch { return null; }
}
