# SPEC-2452 · Bound native Broker metadata

Active under SPEC-2202 R5–R7 and #2379. Tracks #2452.

## P1 · Contract and evidence

Project the existing operator v2 Broker rows only from enrolled native Broker authority under #2300 and #2338. Use typed metadata operations with fixed peer transport, bounded timeouts and no secret values in HTTP, logs, worker or receipts. Freeze authenticated, actor-scoped 25-row pages under #2449. Prove actual Rust Client reads, role refusal, malformed cursors, missing references, changed scope, peer drift and restart with a generated private Broker. Any absent or inconsistent authority must fail closed.

## P2 · Boundaries

No live customer workspace, mutation of existing releases, promotion, or GA declaration. Preserve previous readers and record exact candidate identity, host, source and unresolved prerequisites.

## P3 · Released producer compatibility

Apply SPEC-2459 P1–P2 for the literal generated-create source ID. Require a populated genuine Broker in addition to the isolated management transport and unchanged malformed-neighbor denials.
