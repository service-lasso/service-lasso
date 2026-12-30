# SPEC-2464 · Cooperative workflow claim coverage

Development #2464, #2348 under #2379, #2422, #2340 and #2425.

## C1 · Distinct durable schema and custody

Preserve workflow ledger versions 1 and 2 and retention-only version 3. Admit cooperative execution only using a distinct version 4, with immutable owner and workspace bindings and persisted run/task/attempt claim identity before effects. Current command custody remains the single process owner. A running child remains pending until its actual terminal outcome; cancellation and lost custody must never fabricate completion or permit replay. Preserve synchronous routes and unsupported modes.

## C2 · Cross-ledger coverage and bounded retention

Validate command journal seals, coverage epoch, claims and retained floor evidence against the workflow ledger before recovery or readiness. Retirement may remove only a contiguous prefix of safe settled generated occurrences; never retire live, uncertain, failed or replayable claims. Preserve stable identities, family boundaries, downgrade refusal and pressure limits. Refuse mismatches and ambiguous interrupted effects without mutation or authorization.

## C3 · Proof

Use real owned command effects, mixed families, repeated execution beyond both ledger capacities, cancellation, interrupted retirement, restart and corruption/coverage refusal; check prior readers and retained legacy formats. Retain generated-source, installed package and native-platform evidence separately, use distinct exact-head review, protected checks and postmerge verification. No live migration, release, deployment or automatic rollback selection.
