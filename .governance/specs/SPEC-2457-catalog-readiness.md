# SPEC-2457 · Live catalog package readiness

Active under SPEC-2202 R5–R7 and #2379. Tracks #2457.

## P1 · Contract and evidence

Exercise the approved #2447 index and real release selectors on all entries with no local cache, embedded binary, execution or writes to any service directory. Bind archive bytes to the digest, check the manifest and resource constraints, and emit per-entry refusal codes without exposing remote bodies or URLs. Distinguish a readable selection from an installation or OS qualification. Declare catalog parity only after actual platform-matched installation and rollback evidence. Track publisher coordination separately.

## P2 · Boundaries

No live customer workspace, mutation of existing releases, promotion, or GA declaration. Preserve previous readers and record exact candidate identity, host, source and unresolved prerequisites.

## P3 · Dependency qualification

The source in `rust/acceptance/audits/catalog-readiness.rs` consumes #2447.
For isolated development proof, use a temporary archive of d57c31e7 containing
the rust directory and copy this source to rust/core/examples/catalog-readiness.rs.
Run locked Cargo test, strict Clippy and build for the catalog-readiness example.
Run its executable with an empty PATH. Treat any unresolved entry as failure
and preserve its report. Wire the example into the normal build and test
workflow after the prerequisite lands, then rerun on the integrated revision.
