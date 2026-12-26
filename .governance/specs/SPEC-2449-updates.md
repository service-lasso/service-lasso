# SPEC-2449 · Expose verified native update grants and confirmed operations to operator v2 clients

Active under SPEC-2202 R5–R7. Tracks #2449.

## P1 · Public contract
Follow the current operator update form, lifecycle bindings and unchanged TS/Go/Rust clients. The protected MCP update owner exists but public HTTP does not expose equivalent grants. Bind exact source and candidate, metadata-only checks without confirmation, download and explicit force/install, terminal receipts, revocation, notifications and guarded rollback under real native ownership. Keep scope separate from managed hooks #2395 and API grammar #2443.
Preserve the existing operator v2 wire format. Report missing capability explicitly and fail closed on malformed input, incomplete evidence or an unreachable owner.

## P2 · Ownership and recovery
Only the active workspace owner may publish changes. Recheck authority and the bound inputs before mutation. A retry after loss of response must never duplicate the effect. Keep uncertain outcomes visible.

## P3 · Evidence
Exercise real Rust HTTP with unchanged clients and isolated fixtures. Include stale, unauthorized, interrupted and replay cases, prove negative paths leave protected files unchanged and record platform limits. No automatic GA claim.

## P1–P3 · Stopped service slice

Keep the eight-action availability contract. Check accepts omitted or null
confirmation fields and only an owner-issued metadata plan. Download requires
its own phrase. Installation accepts only the selected candidate tag under
the fresh update-form revision. The operator v2 grammar rejects force input.
Explicit override stays on the separately confirmed MCP path. Managed hooks
remain #2395. Revalidate the staged receipt before preview and admission.

The installed page reports the committed selection and preserves its rows
across a traversal for 60 seconds, bounded to 128 pages and 4 MiB per owner.
Use an empty-PATH gateway with generated local v1/v2 receipts and a second
service to test actor separation, stale input, file drift, cancellation, exact
replay after restart, and committed tag readback. Separate SDK and legacy
reference suites cover force and the original wire contract. This fixture
does not qualify live provider acquisition, managed restarts or a GA host matrix.

### Peer sessions and client consumption

Bind public operator routes separately for every live browser session, retaining
the established direct-token namespace. Recheck session membership after the
policy response and again at deferred dispatch. A revoked reservation must settle
without a release check. Two concurrent administrator logins exercise attempts
to cross-confirm, read, cancel, traverse and replay. Observer grants fail with
permission denial. The operator wire phase is preflight during queued status.
The internal ledger and MCP representation remain unchanged.

Pinned TUI source 62969fc4273e673e529c30068d403098f15fa4c3 consumes the real
HTTP grants with an empty PATH, follows three original receipts and checks the
committed tag. A separate restart confirms the installation. No independent
download artifact verification by the client is inferred.
