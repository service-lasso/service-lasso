# Development · #2542 · Installed TUI candidate

## C1 · Native client input
Extend #2384 and #2533 with a separate Linux x64 development trial under
#2379. Require a trusted TUI archive pin, executable pin and matching
version/revision, canonical single USTAR member, no extensions or other
payload and exact empty-PATH process identity before live interactions.
Keep existing source and catalog qualification classes separate.

## C2 · Proof
Exercise the actual prior/current/prior and signed recovery paths using
the same pinned TUI and current CLI. Test inventory, identity and byte
changes. Preserve host, packaging, release and product-parity gates.
