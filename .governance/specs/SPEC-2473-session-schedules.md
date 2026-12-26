# Browser schedule identity

Active #2473 under #2381, #2449, #2472 and #2379.

## B1 · Ownership
Keep direct Admin schedule identities stable across restart. Use the
existing PublicActors scoped session identity for browser schedules on
both service action and native cooperative routes. Verify a current
authenticated session at admission and each dispatch. Do not give a
browser session permanent direct-token authority or let a peer read,
cancel, deduplicate or revive another session's run.

## B2 · Recovery
Recheck before every effect. Reject queued work after logout, expiry,
credential rotation or session loss on restart. Cancel an owned active
cooperative claim through its existing controller and retain ambiguous
outcomes. No implicit cross-owner migration. Never infer a new grant
from a prior receipt. Prove direct-token restart separately.

## B3 · Evidence
Exercise real gateway sessions, different simultaneous callers, built-in
and cooperative routes, pending effects after logout or restart, durable
failure, active cancellation, no repeated effects and no peer disclosure.
Preserve direct clients, previous reader gates and default production state.
