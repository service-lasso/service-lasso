# Supervised audit, cancellation and archival (#2250)

Active extension of SPEC-2202 R5, #2207, #2234 and #2249. Persist reference
audit JSONL bytes with the owning supervisor generation. Verify existing bytes
before append and on reopen. Never infer a verified chain for legacy receipts.
Use bounded, immutable completed segments with an explicit checkpoint before
rotation. Reject changed or missing segments, lost ownership and insufficient
capacity before starting a new effect. Record only public identifiers,
outcomes and timestamps. No credentials, phrases, raw keys, commands or paths.

Allow cancellation of an accepted pending operation by its actor before
dispatch, refuse unrelated identities, and never redispatch an ambiguous
operation after restart. Keep terminal replay safe across retention and
capacity handling. Test real process effects, filtering, visibility, corruption,
interruption and reopening in dedicated workspaces. The unattended entry
point is rust/acceptance/operations.mjs ABSOLUTE_BIN_DIR. Incomplete stages
must fail full qualification. No live data access or migration.
