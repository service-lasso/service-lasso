# Development · #2507 · Bounded preferred-port alternatives

## P1 · Admission

Under #2267 and #2252 allow only explicit inclusive ranges on already
supported preferred local IPv4 inbound TCP endpoints. Validate default in
range and a per-service budget of 256 candidate slots before any bind.
Reserve fixed declarations before alternatives. Use the reference preferred,
ascending then wrap order in src/runtime/ports/allocation.ts. Only local
address-in-use can select another port. Never alter the source manifest,
relax URL validation, publish a host lease, scan external hosts or add
implicit fallback to declarations without ranges.

## P2 · Launch and verification

Retain sockets through selector expansion, materialization and the existing
custodian handoff. Carry the selected port through URL, environment, arguments,
health, and live configuration verification. On failure release every socket.
Renege on no existing file or drift check. On a fresh launch negotiate again.
No persistent preferred-port history or global registry equivalence claim.
Prove exhaustion, wrap, malformed input, partial rollback, actual child health,
drift and restart with generated workspaces. Require locked tests, Clippy,
independent review, signed pushes and protected postmerge proof.
