# SPEC-2185 · Rust Core migration pilot

Active · Development · #2185 · 22 December 2026

The owner requested three parallel prototypes to evaluate a native engine and
API. The reference is develop 514155441fd8fdddd6862311093a6f409a39d044.
Production remains TypeScript. None of these experiments may take ownership of
a live workspace, register a daemon, update an installation or ship in Core.

## R0 · Scope and compatibility decisions (#2185)

- Separate the reference harness (rust/compat), engine (rust/engine) and
  supervisor (rust/supervisor). Use isolated Cargo manifests and locked builds
  so changes can land independently. No Node or npm runtime dependency for
  either native binary. Node remains appropriate for the comparison harness.
- The only shared engine input is an explicit sanitized JSON snapshot. Allow
  manifest planning fields, endpoint references, host selection and synthetic
  observations only. Never copy credentials, commands for execution, environment
  values, workspace files or logs into public responses or retained evidence.
- A single request to the engine's plan command reads JSON on stdin and emits
  one JSON result on stdout. Pin the exact versioned schema and examples in
  the workstream documentation. Preserve graph direction, ordering, field
  presence and error behavior. Reject unsupported inputs visibly. R1 and R2
  agree the schema before implementation. R4 consumes the same model.
- The supervisor owns only children it creates for the experiment. Exactly one
  engine generation can issue accepted instructions. No PID-based adoption,
  real service control, live upgrade, migration of persisted state or release
  authorization. API reconnection and service continuity are separate claims.

## R1 · External compatibility runner (#2186)

Use the actual built TypeScript registry, dependency graph and host selector
as the oracle. Drive a selectable executable with the same sanitized input.
Compare outputs including order, omissions and errors. Record any normalization.
Include catalog and adversarial cases, deliberate mismatches, bounded execution,
invalid output, failed processes and detection of fixture changes. Retain a
repeatable baseline with input size and timing methodology. Tests must run
independently of R2, then pass against the real binary before milestone closure.

## R2 · Native snapshot planning (#2187)

Implement read-only manifest projection, registry, edges, dependency order,
shutdown order, capability resolution and host selection. Exercise disabled
and pinned providers, missing or ambiguous dependencies, cycles, equal order,
non-ASCII identifiers, legacy ordering, endpoint changes and unsupported hosts.
Document limits where selectors or collation differ. Compare the current
sanitized catalog and synthetic cases. No starts, installs or state writes.

## R3 · Supervisor experiment (#2188)

Use real disposable processes. Keep an owned service and its listener running
across planned engine replacement and an induced engine crash. Use a bounded
probe independent of the engine to verify identity and responsiveness before,
during and after transition. Reject stale generation requests, prove the new
generation works, and explicitly shut down all owned processes. Test failures,
timeouts, cleanup and an unrelated process remaining untouched. Run native
Linux and Windows checks and distinguish tested hosts from modeled behavior.

## R4 · Read-only operator API (#2187)

Serve the snapshot on a separate authenticated numeric loopback endpoint.
Support existing operator/v2 discovery and the projections needed for the Rust
TUI Stack, Dashboard and Graph. Deny unauthenticated reads of protected data,
mutating requests and unsupported actions. Bound requests and exposure.
Exercise a real attached existing TUI against the prototype. Compare identities
and counts to the input, including an empty catalog. No fixed service counts.

## R5 · Integration and decision (#2185)

- Verify independent reviews, normal develop merges and exact integrated
  tree tests. Run automated comparisons, negative controls, a real terminal
  session and fault-injected process tests. Record host, compiler, reference,
  inputs, performance observations, limitations and evidence disposition.
- The first demo is accepted only with reproducible results and explicit
  classification of gaps. Unresolved parity, process safety or ownership
  failures block the affected claim. Track remaining migration work separately.
- Keep SPEC-2177/2178/2179 catalog and payload rules and existing release
  gates intact. Future production choices about trust, upgrades, SDK objects,
  privilege, persistent state and default cutover need their own review.
