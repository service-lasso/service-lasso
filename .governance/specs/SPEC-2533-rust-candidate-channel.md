# Development · #2533 · Rust candidate signed trial

## C1 · Verified inputs
Under #2384, #2290 and #2379 verify source-built Linux x64 Core and Rust CLI
archives against pinned hashes and internal provenance. Require the exact
independently pinned Rust TUI build and three pinned Rust fixtures. Verify
all inputs before execution. Refuse malformed inventory and altered bytes.

## C2 · Continuity
Run #2531 with verified copies in a private directory and empty product PATH.
Bind every stage and all five participant hashes to the selected inputs.
Check final file identities. Emit only bounded local proof including source
revisions, never qualify the public channel, production or other hosts.
No live adoption, new update trust or publication.
