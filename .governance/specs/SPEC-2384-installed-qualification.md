# Installed Rust-only qualification (#2384)

Active under #2379 and #2202. Preserve all independent owner release gates.

## Q1. Candidate identity

Bind explicit trusted archive SHA-256, artifact role, version, native host,
source revision and executable hashes independently of the bundle. Reject
unexpected members, duplicate metadata, substitutions and mixed targets before
running code. A source-built rehearsal is always unqualified. Keep test tools
outside the installed product. Use disposable private directories and generated
credentials, no ambient profile, no Node or Go on product PATH, and no deployment.

## Q2. Executable proof

Drive the canonical installed Core launcher, its API and MCP, and the Rust CLI
and TUI. Require live authorized actions and actual denials with state readback.
Verify worker recovery with continued service ownership, CLI and TUI reconnection,
and version rollback with durable state and prior admission. Use bounded HTTP,
process custody and teardown. Do not return raw child output or credentials.
Preserve evidence on uncertain cleanup. Count each successful observation only
for the component and artifact actually exercised.

## Q3. Completeness

Require one matching, complete installed receipt per target across Linux,
macOS and Windows on x64 and arm64. Bind the same release set to all probes,
including operator artifacts acquired from the catalog, migrations and rollback.
Reject duplicates, source-only or missing evidence, skipped/failed gates,
unexpected results and unsupported scope. Never substitute a demo, synthetic
receipt or cross-compilation for a native run. Qualification is technical
evidence only. The release owner declares GA.

The first isolated slice exercises exact local Core and CLI archives with
real HTTP and MCP requests. Keep the overall gate explicitly closed pending
published artifacts, all host proofs, TUI and rollback integration.

## Q4. Linux live recovery

During each version visit keep the actual Rust TUI connected in a private
terminal. Use a separately pinned development executable only as explicitly
unqualified evidence until the catalog points to an admitted Rust archive.
Require original service and TUI continuity and advancing service uptime.
Interrupt only the exact child worker of this rehearsal's held launcher and
gateway, after verifying ancestry and executable identity with an open
pidfd. Require a newer epoch and verified replacement, then compare the
original receipt and live service PID. No signal to records or foreign PIDs.

## Q5. Four-host launcher candidate matrix (#2705)

The source-built launcher candidate gate requires native Linux and Windows x64
and ARM64 runs on the same checked-out revision. Each native compiler host and
image target must match the runner, locked toolchain, archive manifest and SHA.
Require actual startup, archive-owner and lifecycle success and a complete set
of exactly four same-run receipts; reject missing, duplicate, stale, mixed,
failed or substituted receipts. Darwin is deferred, never a passing row. This
source-built evidence does not satisfy Q1–Q4 installed release qualification.
