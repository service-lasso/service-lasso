# #2429 — Operator v2 service preferences

Active development under #2379 and #2248. No production admission.

M1. Admin and Observer can read the operator envelope for a known service. Only
Admin may PATCH. Reject queries, unknown fields, missing edits, stale revisions,
nonboolean favorites and non-null positions other than exact x/y integer pairs
within ±100000. Return unavailable for nonrepresentable legacy positions.
The supervisor owns request data, the policy worker receives no patch values.
Expose capability and scope requirements in discovery. Responses are no-store.

M2. Store preferences in the existing direct metadata ledger. Bind opaque tokens
to workspace, service and persisted change generation, independent of reader.
Keep unchanged operator edits stable and reject stale A→B→A edits even after
audit eviction and restart. Commit direct edits and operator changes with the
same stamp, preferences and bounded audit atomically. Prior strict ledger
readers must refuse stamped data. Rollback requires compatible admission under
#2425. Never infer a Core preference from local TUI pins.

M3. Exercise real HTTP in an isolated workspace, compare reference CAS behavior,
prove role, invalid-input, reopen, conflict, legacy and explicit clear cases,
and qualify unchanged clients and Rust Graph under service-lasso-tui#374.
