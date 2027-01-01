# #2430 — Durable Inbox review

Active development under #2379, #2248, #2319 and #2318.

I1. Store the actual observation time and optional validated service identity
alongside the closed native fact. Never reconstruct historical timestamps or
infer a missing source is empty. Counts and rows share one atomic workspace commit. Keep the original strict counts document readable by efcb2d46. Save optional review metadata separately by observation digest in that same commit. Never overwrite invalid metadata, synthesize missing historical detail, or reinterpret an older count-only observation.
Older count-only rows remain countable but cannot furnish a page. Missing,
incomplete, overflowed or divergent sources refuse page and review. Require
compatible rollback admission (#2425) before production adoption.

I2. Authenticated Admin and Observer GET /api/operator/v2/inbox. Match reference
filters, order, limit 1–25, redacted rows, bounded 60-second snapshots and
opaque continuations bound to actor, route, query and owner instance. Retain
no more than 128 snapshots within a bounded aggregate memory budget. No
invented grants. Negotiate reversible review capabilities via mutations=cas.

I3. Only Admin PATCH /api/operator/v2/inbox/{rowId}. Recompute the exact
projection, require a live sourceRevision and row membership, accept mark_read
or set_visibility only. Serialize through the owner, atomically persist audit
and state, reconcile counts, and read back. No raw body to the policy worker.
Do not authorize through replay, snapshot possession or stale state.

I4. Generated private native owner with real failed actions, reference
projection comparison, negative permissions, queries, paging, stale/foreign
revisions, expiry, owner restart, counts and worker IPC checks. Exercise
unchanged and Rust clients under service-lasso-tui#374. No live adoption.

I5. Integration with current develop preserves existing lifecycle metrics in the
same atomic commit as Inbox counts and details, current metadata and Doctor
routes, and all owner-side privacy and authorization checks. Existing Inbox
review routes remain the only added surface; no new aliases or unsupported
source material are inferred. Re-run native and reference Inbox proof and
retain earlier failures separately.
