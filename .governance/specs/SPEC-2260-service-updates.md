# Supervisor service update transactions (#2260)

Active, SPEC-2202 R5 and #2249. Keep service catalog updates separate from
supervisor self-update. The only source is a changed, pinned catalog entry
for the same service and GitHub repository, host and stable manifest policy.
Do not accept arbitrary asset arguments or embed artifacts in npm. Refuse
unrelated changes, unpinned releases and stale checks or confirmations.

Check, stage and install are independent steps. Keep an exact verified
selection in the normal catalog cache. Persist only bounded, validated
candidate metadata under supervisor custody. Revalidate the catalog and
cache before installing. Installation requires a stopped service. A running
service or force request must never grant permission to stop a process.
Preserve working data and original installed receipt on a failed candidate.
Do not auto-adopt an uncommitted catalog on reopen.

Require an independent update role, confirmed download and install,
idempotency and result redaction. Use the unchanged SDK with disposable
offline catalog releases and a generated workspace. Prove check, staging,
installation, replay, corruption refusal, source changes and recovery.
Retain failures in the acceptance inventory. No production input or rollout.
