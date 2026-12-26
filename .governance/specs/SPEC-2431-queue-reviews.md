# #2431 — Native operator Queue

Active under #2379, #2248, #2207 and service-lasso-tui#374.

Q1. Record queue items through the authenticated Admin action-record contract.
Use a strict, bounded owner journal with the existing workspace generation
and sealed audit. Preserve deduplication, reopened state and acknowledgement
history. Refuse unsupported payloads, collisions, corruption, quota exhaustion
and unavailable sources before changing durable state. No imported data
adoption. Old lifecycle readers must reject an active queue.

Q2. Match the operator Queue page, service/status filters, deterministic row
plans, order and review replies. Admin and Observer can read. Only Admin
may acknowledge or defer with a current issued revision. Validate UTC deadlines
and scope. Bind expiry, actor, service, route, query and catalog to each live
snapshot. No evidence, secrets, private paths or request bodies in worker IPC.

Q3. Only an open service row with a closed, supported remediation, complete
source and current preflight may yield a typed queue_plan_execute preview.
Revalidate at confirmation, persist claim before dispatch and acknowledge
only a successful effect. Expose noncancellable durable operation status.
Never repeat an ambiguous effect during recovery or replay. Unsupported
remediations stay unavailable pending the corresponding native capability.

Q4. Use unchanged reference projection and clients, real generated effects
under empty PATH, stale/actor/expiry/refusal, interruption, duplicate and
reopen tests. No production use, deployment or GA claim.
