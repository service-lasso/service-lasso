# Development · #2529 · Interrupted protected copies

## P1 · Closed prefix
For #2286 R2–R3 generated Linux workspaces only, allow explicit resume
after a durable complete member under both existing exclusions. Recompute
the ordered prefix from the bound inventory, require exact private tree,
source, lock, names, owner and contents before appending missing members.
Never replace, unlink, or write into a partial file. Reject gaps, unrelated
entries, redirected paths, foreign or changed state and premature markers.
Keep full verification and exclusive publication. No live import.

## P2 · Proof
Physically kill a real writer during copy and a resumed writer before
publication. Exercise prefix conflicts and exact unchanged prior members.
Require existing previous-reader, revoked identity and once-only operation
proofs. Report only bounded non-sensitive observations. General protected
adoption, release and trust decisions remain independent.
