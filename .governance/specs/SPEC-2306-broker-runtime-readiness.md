# Protected Broker runtime readiness (#2306)

Active · Development · Parent #2266 · Consumer #2300

## R1 · Protected presence

Provide a redacted, read-only native projection of the reference
`.service-lasso/secretsbroker/runtime-credentials.json` version 1 and encrypted
`store.json`. Reuse native state owner/ACL, no-follow, regular-file, hardlink,
size, replacement and duplicate-key defenses. Read only the fixed owned paths.
Validate workspace identity, required credential fields, exact workspace paths,
transport and current-owner transport binding. Store schema must be version 1,
serviceId @secretsbroker, with an object secrets inventory. Presence inspection
is bounded to the native 4 MiB quota; oversized stores fail closed. No raw credential document, credential bytes,
or path details enter the public projection or error text.

## R2 · Recovery semantics

Project credential presence, protected-store presence and credential version.
Only a successful inspection with both absent can represent a fresh workspace.
An existing store with missing/invalid credentials, invalid owner/permissions,
redirection, malformed records or unsupported version must never become fresh.
Initialized identity/store remains initialized when a private Broker availability
probe reports locked or unavailable. Disk presence does not establish unlocked
or reachable readiness. A crate-private metadata-only equality witness binds credential bytes, held
workspace/Broker directory identities, and the pinned reference logical
keyId/vaultId/rootActorId verified against the credential masterKey and fixed path.
This witness never authorizes replacement-store adoption or proves decryption;
explicit enrollment and a genuine private Broker probe remain required.
A separate crate-private root/owner commitment is available before credentials
exist, binding verified held root identity, exact admitted path and actual UID/SID.
It grants no adoption authority and exposes no raw owner/path details. Revalidate current protected store schema and
fixed path each time; legitimate atomic store replacement preserves the witness.
HTTP #2300 owns that projection; no bootstrap mutation
or credential generation is included here.

## R3 · Proof and delivery

Use generated isolated private fixtures for fresh, valid, missing store,
missing credentials with existing store, cross-workspace, malformed/duplicate
JSON, invalid transport/binding, unsupported versions, redirected/hardlinked and
untrusted files. Preserve existing state custody tests and compile downstream
consumers. Distinct review, required checks, normal develop merge and postmerge
proof remain required. No live credentials, host trust changes or release.
