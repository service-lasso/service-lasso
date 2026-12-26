# Native external command delivery

Active #2471 under #2381 S2, #2333, #2340 and #2379.

## E1 · Admission
Use the existing confirmed service action endpoint and actor-bound command
owner. Source fields are untrusted selectors, never credentials. Preserve
manual validation. For Dagu or scheduler require an authenticated current
Admin, explicit confirmation, a known active schedule with exact parameters,
bounded workflow and schedule metadata, and the same pinned executable,
payload and permissions as every other command. Forbid caller actor, step,
parent, shell, inline scheduled payload, manual-only declarations and
implicit Doctor or lifecycle hooks. Never materialize a recurrence here.

## E2 · Identity and effects
Bind the authorized source, workflow, schedule, request, current definition
and verified private input to the claim. Populate the literal child environment
and redacted terminal metadata only from validated context. Never repeat a
completed or uncertain effect, including after owner restart. Refuse changed
context for an existing key. Keep scheduler-owned recurring claims distinct.

## E3 · Proof
Use actual isolated native command and handler fixtures on the reference
route. Test successful effects, replay, source and schedule changes,
private references, disabled, unknown and manual-only denials, forged
identity, observer, restart and no recurrence. Preserve earlier action,
Dagu and schedule tests. No live installation, adoption or release.

### E1.1 · Source compatibility

SPEC-2280 BOUND-2 remains Manual for directly parsed HTTP actions. Only
the separate E1 delivery verifier may return a typed external occurrence
after validating the authenticated administrator, declaration, confirmation
and exact occurrence metadata. Its decision, never the raw request value,
is the projection and child source. Neither a declared schedule nor input
metadata grants a new permission. No peer or scheduler credential is inferred.
