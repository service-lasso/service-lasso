# Protected return snapshot

Active #2485 under SPEC-2286 R2–R4 and #2379. Linux x64 generated rehearsal only.

## P1 · Capture
Run the normal closed preflight and preserve its native workspace lease.
After previous owners and the real Broker stop, hold the previous writer lock
during capture. Require exact private originals including member hashes,
complete manifests, receipts, history and once-only effect. Stage each file
privately with exclusive creation and sync before publishing a complete
directory without replacement. Recheck inventory and source before commit.
No raw protected data in public evidence or native journals.

## P2 · Readback
Reopen under fresh custody. Validate the entire tree, ownership, permissions,
file types, link counts, byte hashes, closed member set and prior readers.
Reject incomplete, substituted or divergent copies. Kill between durable stage
and publication, exercise refusal of interference and verified recovery, and
check that all originals and the once-only effect remain unchanged.
Automate with generated reference credentials, pinned Broker and real binaries.
Never start from a live path or treat preservation as adoption, restored
authorization, replay admission or write handover.
