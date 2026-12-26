# SPEC-2447 · Implement native operator catalog paging and bound package installation

Active under SPEC-2202 R5–R7. Tracks #2447.

## P1 · Public contract
Follow src/server/operator-v2-catalog.ts and unchanged clients. Implement real source resolution and registration-aware paging, availability, selected-package preview and confirmed install, exact catalog pins, dependency and path checks, actor and revision binding, replay and restart without duplicated files. Prove real native catalog on generated fixtures with no unapproved artifact source. Keep standalone artifact install distinct from catalog installation.
Preserve the existing operator v2 wire format. Report missing capability explicitly and fail closed on malformed input, incomplete evidence or an unreachable owner.

## P2 · Ownership and recovery
Only the active workspace owner may publish changes. Recheck authority and the bound inputs before mutation. A retry after loss of response must never duplicate the effect. Keep uncertain outcomes visible.

## P3 · Evidence
Exercise real Rust HTTP with unchanged clients and isolated fixtures. Include stale, unauthorized, interrupted and replay cases, prove negative paths leave protected files unchanged and record platform limits. No automatic GA claim.
