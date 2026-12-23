# Service update HTTP compatibility #2271

Active under #2248 and SPEC-2202 R5–R7. Exercise authenticated list and
per-service reads against the actual previous API. Preserve the empty
update shape and timestamp, service IDs, order, role denials and safe
selector rules. Bind checked, staged and installed snapshots to the
supervisor-owned #2260 ledger. Never report an empty state for an unknown
or unprojectable ledger entry. Do not expose filesystem paths or raw
credentials. Require durable permissions, audit, inbox and confirmation
rules before admitting mutations. Compare check, download, install and
rollback readiness against generated catalog candidates and prove digest
and replacement failure before qualification. No release channel change.
