# SPEC-2425 · Readiness and rollback journal compatibility

Active under #2425 #2379 #2384. The prior gateway could print ready
before discovering an unsupported workflow occurrence.

## J1 · Startup ordering

Before starting a desired or autostart service, and before publishing readiness,
the native gateway must validate operator and workflow journals under workspace
custody. Retain the workflow lease through owner shutdown. Reject malformed
or unsupported journals without deleting, resetting or reissuing effects.
Do not convert read errors into empty history. Preserve direct Core callers,
private editor mode, existing service recovery and healthy gateway behavior.

## J2 · Rollback admission

Candidate reader compatibility must be established before launching any older
gateway on an active workspace. A historical ready line is insufficient.
Preserve recoverable previous snapshots and refuse ambiguous or unproven
operator, workflow, doctor, command, release and trust state before rollout.
Use real old readers only on isolated generated data. No live adoption.

## J3 · Verification

Prove incompatible workflow and operator ledgers cause no ready event or
service effect, with durable desired or automatic startup. Check evidence
bytes, restored valid startup, restart, interrupted operation reconciliation
and linked clients. Keep rollback admission open until every candidate and
supported host has independent proof.
