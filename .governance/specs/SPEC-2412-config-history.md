# SPEC-2412 · Native configuration history and recovery

Active under #2412, #2379, #2270, #2248 and SPEC-2202 R5–R7.

## H1 · Private sources and public reads

Read only revision identities already owned by the bound editor. Require an
authorized operator. Bind pagination to the actor, service, revision and
expiry. Return only public revision metadata and exact content hashes. Use
the reference limits and line ordering. Redact before comparing lines and
before truncation. Suppress whole private subtrees and host-specific launch
details, including continuation lines. Never serve raw backup documents,
absolute paths, credentials or private launch values. Drift reads remain
separate from history and must come from actual managed files.

## H2 · Restore

Bind the selected immutable backup hash and identifier, current document
hash, service, definition, model epoch, actor and deadline into one guarded
plan. Require exact confirmation. Revalidate editor ownership and the full
replacement graph before publication. Use the durable editor transaction,
record service_configure, and require byte readback. Refuse actor changes,
source drift, stale confirmation, replay substitutions and unknown outcomes.
Retain artifacts for recovery on interruption. No arbitrary file input.

## H3 · Evidence

Exercise real private generated history with no product-side JS or Go.
Compare bounded diffs and projections to unchanged reference functions. Prove
read denial, pagination, malformed data, expiry, restart, duplicate execution,
interruption and previous-reader behavior. Exercise the actual Rust client.
Keep unsupported platforms and incomplete contracts open. No live writes.

### H3 · Login audit integration

A successful local sign-in commits an audit event and advances the workspace
generation. Refuse a pre-login plan without changing the document. Refresh
the plan, deny the other session on that fresh plan, then require a successful
owner restore and durable replay. Exercise the previous login-aware reader.
