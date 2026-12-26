# SPEC-2464 · Cross-journal recurrence retention

Active under #2379, #2422, #2348, #2340 and #2425. This supersedes the
proposed v3 ledger number in SPEC-2348. HTTP v3 does not change.

## C1 · Admission
Keep workflow versions 1 and 2 and retention-only version 3 readable.
Reserve version 4 for cooperative families, with or without retired slots.
Earlier readers must refuse before readiness. Keep increasing, unique run
identities across holes. Require both journals before command recovery.
Keep existing workflows, manual command records and their replay keys.

## C2 · Coordinated retirement
Only retire contiguous successful or fully skipped generated slots. Keep
the submission, latest slot, failed, active, retrying, cancelled, uncertain
and manually replayable records. Never remove a claim without an exact
persisted successful outcome. Keep a compact owner-side per-family high
water mark bound to the family identity and cutoff. Persist this evidence
with removal of the associated commands before storing the new workflow
boundary. On interruption admit only the matching retired boundary or the
matching still-present completed prefix. Never replay an effect on recovery.
Bound memory, journal size and retained families. Stop safely under pressure.

## C3 · Proof
Exercise mixed families past the 128 command and 1,024 occurrence limits,
restart before and after compaction, old readers, stale or missing ledgers,
terminal-state mismatch, idempotent cancellation and actual gateway effects.
Run existing schedule, command, private payload and journal tests unchanged.
Generated isolated workspaces only. No production cutover or release.

## C4 · Stopped rollback reader (#2425 J2b)

Extend the offline candidate reader with command journal seal, schema,
terminal-state and workflow coverage checks under both leases. Reuse the
normal opening decoders and coverage proof. Reject missing or altered
state, uncertain claims, stale or missing workflow evidence, interrupted
publication and pending schedules without consuming recovery. Compare the
exact state and ledger before and after each probe, including an actual
compacted, cancelled schedule and a subsequent successful restart. Return
a distinct scoped receipt that cannot authorize selection. Do not promote
a previous operator-only probe to linked evidence.
