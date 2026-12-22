# R1 snapshot compatibility harness

Issue #2186, SPEC-2185 R1. Development-only tooling. The production TypeScript
engine remains supported; this directory is not a release payload.

Build the actual oracle modules first, then run the independent harness tests:

```sh
npm run build
node --test rust/compat/compat.test.mjs
node rust/compat/runner.mjs -- /absolute/path/to/lasso-snapshot plan
node rust/compat/benchmark.mjs -- /absolute/path/to/lasso-snapshot plan
```

To compare the actual TypeScript subprocess without any native prerequisite:

```sh
node rust/compat/runner.mjs -- node "$PWD/rust/compat/reference.mjs"
node rust/compat/benchmark.mjs
```

Optional positional JSON fixture paths precede `--`. Commands are argv arrays,
with no shell evaluation. Candidate scripts and executables need absolute paths
because the runner gives each invocation a fresh disposable working directory.
The candidate gets only PATH and disposable HOME/TMP environment paths. The
5-second default deadline and 1 MiB combined stdout/stderr bound reject hung or
noisy candidates. Nonzero exit, invalid JSON and changed fixture bytes fail.

## Snapshot protocol v1

The selected executable's `plan` command reads exactly one JSON object on stdin,
then exits after one JSON result on stdout. This schema is a prototype contract,
not an operator/v2 or production workspace format.

```json
{
  "schemaVersion": "service-lasso-rust-snapshot.v1",
  "services": [{"id":"provider","name":"Provider"},
    {"id":"consumer","name":"Consumer","depend_on":["provider"]}],
  "platform": "linux", "arch": "x64", "serviceId": "consumer"
}
```

`schemaVersion` is mandatory; missing/unsupported versions are rejected visibly.
`services` contains manifest objects, not discovery wrappers. Inputs are already
sanitized planning snapshots; this is not a substitute for manifest discovery or
validation. The reference wraps each manifest for the actual ServiceRegistry and
DependencyGraph and calls the actual selectArtifactPlatform. There is no
reimplementation of graph policy in the oracle.

The response has `nodes`, `edges`, `globalStartupOrder`, `globalShutdownOrder`,
and `platforms`. Every field is `{ "ok": value }` or `{ "error": "exact message" }`.
Errors are independent: e.g. a cycle still allows nodes to be compared. Platform
values are arrays in input order of `{id,selection}`; selection is `null` or
`{platformKey,definition}`. Other values are the unmodified actual TypeScript
method results. Graph edges point from dependency to dependent.

When `serviceId` is present, include `serviceDependencies`, `startupOrder` and
`reverseDependencies`, each with the same envelope. When `providerServiceId` is
present, include `endpointCutoverImpact`; optional `changedEndpointIds` defaults
to an empty list. Without their respective selectors these fields are absent.
There are no timestamp or duration output fields. JSON object property order is
ignored; array order, field presence, null, value types and exact errors are
compared without normalization. The reference currently uses host ICU locale
collation in some graph paths and ordinal sorting in others; changed host ICU
behavior must be investigated as a compatibility mismatch.

## Fixtures and privacy

`capture-catalog.mjs` regenerates `fixtures/catalog.json` from checked-in
`services/*/service.json` using explicit field projection. The baseline comes
from develop `514155441fd8fdddd6862311093a6f409a39d044` (17 manifests).
Manifest planning fields are id/name/enabled/depend_on/provides/requires/order,
legacy execconfig order, and artifact platform assetName/archiveType. Runtime
commands, environment, artifact source, paths, credentials and workspace state
are excluded. Regenerate only when intentionally reviewing the new baseline;
the runner does not change recorded fixtures automatically.

Synthetic fixtures cover empty/unknown/missing/cycle cases, disabled/ambiguous/
pinned providers, legacy and equal ordering, non-ASCII identifiers, endpoint
change filtering/downstream propagation, exact/legacy/default host selection,
wrong architecture and null exact-platform suppression of fallback. Synthetic
endpoint environment/config values contain only literal selector references.
Tests include deliberate wrong output and writes as controlled fault candidates.
The synthetic command sentinel exists only in test memory and is never executed
by the reference; no catalog service is launched.

## Evidence and limits

`typescript-baseline.json` records Linux x64 / Node 24.21.0 observations of the
actual reference at the pinned baseline. Each workload has ten fresh process
launches. Candidate wall times include spawn, transport and exit; in-process
oracle times are a separate warm observation, including first-use ICU setup.
Neither is API latency, installed-engine readiness or a performance budget.
The catalog and 10/100/1,000 synthetic chains are different workloads. p95 is the
nearest rank over ten samples, useful only as an exploratory baseline.

The runner fingerprints final directory entries, modes and file content before
and after the candidate. That detects persistent changes inside its disposable
cwd, including fixture corruption and service-action marker writes. It is not
an OS sandbox: a trusted candidate may access outside cwd or perform transient
writes/process actions. No absence-of-all-side-effects claim is made. On Unix a
timeout/output overflow kills the candidate process group; Windows kills the
immediate candidate only. Use only reviewed trusted binaries. Native process
ownership, system-wide no-action guarantees, Windows/macOS runtime behavior,
real workspace state, public APIs and production catalog installation remain
outside this R1 proof. R2 differential acceptance requires the actual native
binary in addition to reference self-comparison; R5 owns combined qualification.
