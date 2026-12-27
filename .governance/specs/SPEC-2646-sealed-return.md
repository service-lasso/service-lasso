# Development · #2646 · Full stopped lifecycle sequence

## R1 · Chain and suffix
Under #2287 and #2573 keep the existing short-window verifier strict.
For longer histories use the entire bounded sealed chain through the same
held workspace and require the current snapshot, exact checkpoint and all
128 newest matching receipts. No fallback to the suffix, count inference,
synthesized commands or export of private receipt keys.

## R2 · Closed projection
Reconstruct and compare every public event before emitting its action.
Require canonical revisions, strict increase, a single selected service,
successful complete start/restart/stop cycles, matching launch totals and
stopped state with no pending work or ownership. Reject failures, unknown
effects, partial or altered evidence. No PID, timestamp or grant transfer.

## R3 · Generated rehearsal
Recheck under the existing lease and exact locked catalog before publication.
Exercise more than 128 real actions and prior parser readback in the generated
single-service rehearsal while preserving short-cycle, interrupted publication,
conflict and tamper controls. No changes to live state, prior schema,
restoration authority or full migration qualification.
