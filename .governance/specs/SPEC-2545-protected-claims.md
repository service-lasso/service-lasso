# Development · #2545 · Private legacy claim projection

## P1 · Native admission
Under #2286 R2-R4, validate the generated protected legacy claim set and
irreversible response using the stopped Rust helper. Reject incomplete,
contradictory or duplicate replay identities even when the inventory is
recomputed. A running claim must not authorize retry. No mutation authority,
plaintext export, live source, secret logging or credential translation.

## P2 · Proof
Use real generated records, reference replay, snapshot and reopen. Exercise
native exact lookup vs conflicting fingerprints and invalid status/identity
combinations. Verify original bytes and once-only effect, preserve full
qualification refusals and retain failed generated evidence privately.
