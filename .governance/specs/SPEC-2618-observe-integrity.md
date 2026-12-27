# Development · #2618 · Stopped OpenObserve metadata integrity

## D1 · Qualified inputs
Extend SPEC-2343 under #2285. In the existing generated Linux rehearsal,
a SQLite header alone cannot qualify a store. Before import or return,
check complete metadata through bundled SQLite on a private isolated copy.
Preserve original metadata and application WAL bytes. Reject incomplete or
unverified SQLite sidecars and any failed integrity result. Require source
and copy agreement before publication. No live paths, adoption or changes
to ownership, schema or release selection.

## D2 · Proof
Reproduce acceptance of a header-only input, then reject it, interior page
damage, invalid sidecars and a damaged native return before publication.
Keep the checked-in eight existing refusal checks and exercise actual
pinned OpenObserve ingest, post-import write and old-reader verification.
Run corrupt-store controls under the mandatory native migration tests and
preserve failure evidence. This is one store, not general data admission.
