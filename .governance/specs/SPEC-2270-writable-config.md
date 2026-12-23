# SPEC-2270 · Dedicated native configuration editor

Active · Development · bounded #2352 under #2270 / #2248 · SPEC-2202 R5

## C1 · Explicit catalog authority

Default catalog admission remains read-only. A separate preparation command
creates a new private catalog from validated declarations and binds it to one
explicit native workspace. Never claim or edit an existing source directory.
Only explicit gateway writable-catalog opt-in admits that catalog; retain its
exclusive OS lease for the entire supervisor lifetime. Immutable, foreign,
shared, redirected or unbound catalogs refuse editing. This is a development
profile, not implicit adoption or a live host edit.

## C2 · Narrow authenticated REST editor

GET and PUT /api/services/:id/config are administrator-only. Admit JSON PUT
only for that exact route. The policy child receives the route and operation
intent, never document bodies or credential material. Never return raw
credentials. Refuse unsupported sensitive documents instead of pretending to
provide a lossless editor. Return reference wrapper names and safe relative
paths; absolute host paths are omitted. Metadata GET/PATCH is separately owned.

A PUT requires the current expectedRevision, expectedHash and an actor-bound
idempotency key. Refuse active or retrying runtimes and unknown IDs/fields,
malformed JSON, identity changes, stale revisions/hash, catalog drift and
unsupported definitions before publication. The configured launch program,
arguments, acquisition pins and Broker authority remain immutable through this
editor. No general command endpoint or implicit acquisition is added.

## C3 · Durable publication and recovery

Validate the complete next inventory and graph before publishing. Under both
leases, durably retain the previous content and an exact pending publication
before atomic file replacement. Persist accepted native catalog state before
committing the editor receipt. Reopening may complete an already-published
matching write or abort an unpublished write; it must never silently repeat
an effect. Missing/divergent files, unexpected generations and ambiguous
publication refuse admission without overwriting either copy. Bounded backups
and keyed receipts refuse capacity before effects. Idempotent replay returns
the original result, including after restart, without a second backup/write.

## C4 · Proof and compatibility limits

Use generated private catalogs and identities only. Compare safe document and
save shapes to reference helpers, prove real file changes and backups, restart
and replay, CAS races, lifetime lease contention, immutable/default refusal,
malformed/secret-bearing input, redirection and every publication interruption.
Keep #2248 full qualification red for uncovered profiles. Reference PUT has no
CAS precondition, so unchanged legacy unconditional Admin saves are not qualified
by this explicit strict-CAS profile. General editable launch/Broker declarations
and live workspace adoption remain outside this bounded implementation.

### Fixture custody

Retain the generated configuration fixture on any startup, assertion or
shutdown failure. Report retained ownership before fallible teardown; a forced,
nonzero or unconfirmed close fails the run. Remove only a fully successful
fixture after every owned process has confirmed natural shutdown. Prove startup
failure retention without requiring a running Core or live credentials.
