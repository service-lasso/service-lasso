# SPEC-2449 · Expose verified native update grants and confirmed operations to operator v2 clients

Active under SPEC-2202 R5–R7. Tracks #2449.

## P1 · Public contract
Follow the current operator update form, lifecycle bindings and unchanged TS/Go/Rust clients. The protected MCP update owner exists but public HTTP does not expose equivalent grants. Bind exact source and candidate, metadata-only checks without confirmation, download and explicit force/install, terminal receipts, revocation, notifications and guarded rollback under real native ownership. Keep scope separate from managed hooks #2395 and API grammar #2443.
Preserve the existing operator v2 wire format. Report missing capability explicitly and fail closed on malformed input, incomplete evidence or an unreachable owner.

## P2 · Ownership and recovery
Only the active workspace owner may publish changes. Recheck authority and the bound inputs before mutation. A retry after loss of response must never duplicate the effect. Keep uncertain outcomes visible.

## P3 · Evidence
Exercise real Rust HTTP with unchanged clients and isolated fixtures. Include stale, unauthorized, interrupted and replay cases, prove negative paths leave protected files unchanged and record platform limits. No automatic GA claim.
