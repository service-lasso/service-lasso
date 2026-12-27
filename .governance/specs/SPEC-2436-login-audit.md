# #2436 — Native local authentication audit

Active under #2379, #2317, #2318, #2410.

A1. Valid token login attempts produce the reference auth.local.accepted
or auth.local.denied audit action with fixed role, method, route, outcome,
status and reason. This records credential validation. Session admission
remains separate. Never persist credentials, digest, session token, browser
address, arbitrary input or error text. Invalid HTTP/input and passive reads
produce no login event. Session credentials remain volatile and revocable.

A2. Use only a typed local supervisor message with a closed result, never
policy IPC. Serialize in the existing held runtime with a bounded rolling
journal, two 16-event blocks of verified audit lines, cumulative accepted
and denied counts, and strict admission before restart. The authentication
journal must not consume service-effect replay or audit slots. Keep space
for lifecycle reconciliation. Refuse a session on audit or custody failure.
No untrusted seeding or mutation from GET. Preserve pending lifecycle state.
Prior strict readers refuse the new record, subject to #2425 rollback admission.

A3. Verify actual session issuance and refusal, restart, rollover, corruption,
capacity, private values, malformed inputs and observer role. Rehearse both
installed and explicit source Admin in isolated Chromium, proving that the
first real durable effect initializes #2318 only for proven pristine state.
Require fresh metrics provenance before reporting any successful dashboard.
No catalog repinning, deployment, production migration or GA declaration.

A4. Preserve the previous lifecycle encoding when no login journal or queue
exists. Omit each absent field independently. Retain real journal and queue
records so strict previous readers still reject unsupported state. Exercise
the prior gateway on a restored update workspace and verify that its selection
change invalidates the newer snapshot.
