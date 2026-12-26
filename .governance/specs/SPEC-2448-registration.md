# SPEC-2448 · Implement native allowlisted service registration with durable confirmation

Active under SPEC-2202 R5–R7. Tracks #2448.

## P1 · Public contract
Follow src/server/operator-v2-register.ts and unchanged clients. Implement trusted allowlist, normalized package/repository/revision and safe path policy, native controlled retrieval, availability, preview, typed execution, journaled publication, exact replay and recovery. Reject unknown authorities and never expand allowed hosts through user-supplied input. Preserve local data and legacy readers.
Preserve the existing operator v2 wire format. Report missing capability explicitly and fail closed on malformed input, incomplete evidence or an unreachable owner.

## P2 · Ownership and recovery
Only the active workspace owner may publish changes. Recheck authority and the bound inputs before mutation. A retry after loss of response must never duplicate the effect. Keep uncertain outcomes visible.

## P3 · Evidence
Exercise real Rust HTTP with unchanged clients and isolated fixtures. Include stale, unauthorized, interrupted and replay cases, prove negative paths leave protected files unchanged and record platform limits. No automatic GA claim.
