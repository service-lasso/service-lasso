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

## Source and recovery

The existing direct catalog replacement command remains separate. A supervisor
check uses the manifest's enabled moving update policy and the existing GitHub
release authority. An optional catalog-supplied updates.candidate with a tag
and SHA-256 selects a fixed approved release without a network metadata request.
This explicit catalog extension keeps offline checks deterministic. Both
paths retain the original host, repo, asset name, command and arguments. The
caller cannot introduce a source or executable. The installed override and
staging record bind to the original selection and manifest. A changed catalog
invalidates pending authorization. Commit installation state and selected
identity in one generation. Reopening must select the committed artifact.
