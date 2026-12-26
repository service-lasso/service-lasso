# Development · #2512 · Process health diagnostics

## P1 · Semantics

Extend #2509 with ordered, bounded process-only healthchecks. Preserve
provider readiness precedence and required versus optional semantics.
Never forward raw checks or probe malformed profiles. Keep mixed network,
port mapping and endpoint policy failures explicit. No live adoption.

## P2 · Proof

Compare complete generated REST projections with the reference. Require
process start, actual PID, stop, missing required and optional-only
health, provider, malformed tail, over-bound, role and cleanup checks.
Retain #2268 and #2272 for the remaining profiles.
