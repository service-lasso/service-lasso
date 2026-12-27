# SPEC-2422 · Bounded recurrence history

Active under #2422 #2381 #2251 #2379.

## H1 · Retention and recurrence

Retain every submitted root and its immutable idempotency binding, current
family frontier, uncertain, failed, incomplete and active effects, retry
state, cancellation and disable evidence. Only a contiguous prefix of old
successful or skipped engine-generated occurrences may retire. Normally
keep at least the latest eight generated rows per family. Under count or
byte pressure retain at least the newest one. Manual history is never a
retirement candidate. Surface remaining pressure when no safe space exists.

## H2 · Crash and old-reader safety

Persist retirement through the existing leased atomic replacement, including
the last retired due instant and a monotonically increasing run identity.
Do not backfill retired slots. Validate the retained boundary on reopen.
Only actual retirement may upgrade to a new reader version. Never silently
downgrade it during subsequent submission. Previous readers must reject the
new format without changing evidence. Do not migrate a live ledger or treat
a refusal as automatic rollback. #2425 tracks launch admission.

## H3 · Proof

Use controlled time with actual non-idempotent effects for more than 1,024
occurrences, cumulative bytes beyond the previous cap, restart, original key
replay, family cancellation, failures, interrupted replacement and tampered
boundaries. Retain existing true-pressure tests. Exercise real gateway
recurrence and distinguish unsupported saturation scenarios from evidence.
