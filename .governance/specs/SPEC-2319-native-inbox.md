# Owned native Inbox ledger (#2319)

Active · Development · Parent #2316 / #2248 / #2289 · SPEC-2202 R1/R4/R5

## R1 · Owned source and privacy

Maintain a separate versioned native Inbox document under the supervisor workspace
lease. Only explicit initialization of a genuinely fresh dedicated native source
may publish an initialized empty ledger. Missing/uninitialized/corrupt/unsupported
or capacity-degraded existing sources remain unavailable; absence of reference
`.state/operator-inbox.json` never proves emptiness. Preserve default refusal of
foreign/reference state. No HTTP seed/import endpoint or arbitrary event payload.
Store only closed event identity/type/severity/source/read/visibility metadata;
no body, action, credential, actor string or host path is accepted or projected.

## R2 · Counts and transitions

Expose Runtime::inbox_counts() returning exactly
`{inbox:{counts:{total,unread,read,visible,hidden,byType,bySeverity,bySource,byFilter}}}`.
Use the reference closed keys and count/filter semantics from inbox.ts. Total and
category buckets include hidden items; all/unread/type/error filters exclude
hidden items, while hidden selects them. Preserve read/visibility on duplicate
observations. Explicit read/unread/hide/unhide transitions require current native
revision and known event identity. Bound inventory to 1000; duplicate/replayed
events never double count. Any capacity gap makes the source unavailable instead
of silently manufacturing complete counts.

## R3 · Real producers and atomic persistence

Record only facts from established native lifecycle/monitor/update/security/
workflow producers. Bind deterministic event identities to accepted operation or
observation context. Persist Inbox changes atomically with their native lifecycle
state through the existing journal/CAS. Do not manufacture startup/success notices
or project uncommitted events after persistence failure. Keep unavailable producer
families explicitly unqualified in parent coverage. Metrics owns its independent
module/key; shared Runtime persistence entries remain separate and sequenced.
HTTP role decisions and the redacted read DTO adapter belong to #2316.
A closed lifecycle epoch fences older readers; lifecycle state written without
the epoch alongside an existing ledger makes counts unavailable, never backfilled.

## R4 · Proof and delivery

Compare initialized empty and genuinely populated closed counts against the real
reference counter, including every type/severity/source/filter and hidden errors.
Prove real event generation, dedupe, read/visibility transitions, stale/concurrent
revision denial, restart/interrupted write recovery, capacity/corrupt/missing/
uninitialized refusal, owner/lease/redirected-path protections and redaction before
policy IPC. Run relevant native Linux and Windows proofs. Distinct review, actual
required gates, normal develop merge, matching postmerge proof and clean issue/
worktree closure remain required. No live operator data, import, release or host
trust change.
