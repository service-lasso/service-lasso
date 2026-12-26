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

## Active requirements and proof (Development)
- R1: Preserve authenticated list/per-service status and single-decoded selectors.
- R2: Admin-only POST check (one/all services), download and confirmed install
  execute through the supervisor release ledger; observer/anonymous denials have
  no ledger effects. Reject caller acquisition inputs and unsupported force.
- R3: Return redacted check/download/install results and fail closed for unknown,
  malformed or unprojectable state. Installation requires stopped verified staging.
- R4: Record durable update audit outcomes and failed-update Inbox facts. Existing
  supervisor install records the installed Inbox fact. Never claim rollback ready:
  native release selection does not retain a restorable prior snapshot.
- R5: Unattended generated local catalog proves available, staged, installed and
  reopened status; corrupt staged files reject replacement and preserve prior
  selection, with no runtime secrets, local paths or release-channel mutations.
