# SPEC-2283 · Public native token-mode discovery

Active · Development · #2283 under #2269 / #2248 · SPEC-2202 R5

## P1 · Public reads

Expose GET /api/runtime/capabilities, /api/runtime/security and /api/security
on the loopback native listener after origin/header checks. Match reference
wrapper and contract-version names; security is wrapped once in auth, and
/api/security wraps that response in security. Project only safe actor/policy
metadata. Never expose token values, paths, executable arguments or environment.
Queries do not change route identity. Anonymous public reads do not authorize
any mutation. Tokens select the existing native roles; ingress-like headers
must never create authority.

## P2 · Accurate availability

Capabilities must enumerate the actual generated catalog's public IDs, roles
and enabled flags, while unsupported reference features stay false and absent
endpoint groups are not advertised. Maintain the reference response shape for
clients. Native token-only mode has no identity provider configured. It must
not advertise a provider login URL or claim a trusted-ingress login succeeded.
Positive provider authentication remains #2269's separate dependency.

## P3 · Unavailable first-run provisioning

The native gateway has no Broker first-run credential source. Both GET
/api/runtime/auth/first-run and POST /api/runtime/auth/first-run/acknowledge
must explicitly return 503 first_run_vault_not_ready; never return generated
credentials or an acknowledgement success without durable Broker provisioning.
These errors describe unavailable native provisioning, not a claim that the
reference's absent/pending/provisioned lifecycle is implemented. Keep positive
provisioning and acknowledgement behavior open under #2269.

## P4 · Proof and limits

Use generated catalogs, synthetic identities and real reference/native listeners.
Compare response wrappers/contract identifiers and catalog projections; assert
safe negative capability flags rather than equating unsupported feature sets.
Exercise anonymous/admin/observer metadata and permission boundaries, malformed
and foreign-origin requests, unavailable provisioning and provider/ingress spoof
refusal. Emit a scoped machine-readable receipt with explicit remaining gaps.
Retain the existing #2248 full qualification refusal until all journeys exist.

### Current actor boundary regression

The seven existing MCP-scoped token identities remain admitted only on their
Bearer MCP transport. A public HTTP security read with one of those tokens
reports no HTTP actor and grants no service read or mutation. Ambiguous
standard/local identity headers must fail before any public projection. Prove
both security aliases and every scoped token with generated identities, without
expanding their authentication scope or inventing reference permissions.
