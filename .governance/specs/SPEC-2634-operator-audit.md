# Development · #2634 · Operator v2 Audit

## A1 · Verified facts
Serve authenticated GET /api/operator/v2/audit for the same HTTP readers
as the verified lifecycle audit in #2584. Use only the full chain checked
by the current owner and the existing closed native lifecycle event set.
Never accept arbitrary event metadata, raw command data, legacy history
or unverified rows. Refuse unavailable sources even on continuation.
No storage, scope, release, adoption or MCP changes.

## A2 · Snapshot
Match projectAudit on the newest 500 events before filtering. Report
source truncation independently of query matches. Match projectionPage
limits, query rejection, ordered binding and one-minute continuations.
Bind to the owner, catalog, actor, role, route and non-cursor query.
Keep bounded memory and evict old snapshots. Fresh reads reflect writes.
Return stale conflicts for expired, foreign and evicted snapshots.

## A3 · Proof
Exercise the projection in isolation, then compare real generated HTTP
responses to unchanged TypeScript with #2584 composed in #2379. Include
authorization, invalid filters, tampering, restart, expiry, stable
continuation across mutation, privacy and unavailable sources. Keep
other audit sources explicitly open under #2250.

## Projection reconciliation proof
The isolated projection tests cover terminal-page boundaries, invalid offsets,
unchanged continuation expiry, fresh reads after mutation, monotonic and wall-clock
expiry, owner restart and snapshot eviction. Gateway routing remains separately
composed with #2584 under #2379; this module alone does not prove HTTP adoption.
