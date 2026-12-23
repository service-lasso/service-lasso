# SPEC-2348 — Cooperative workflow terminal ownership

Active Development · #2348 child of #2280, related #2251/#2279/#2340 · SPEC-2202 R5.

## EXEC-1 · Explicit cooperative admission

Keep the existing synchronous ActionExecutor/tick and v1/v2 admission behavior.
Add an explicit cooperative executor and admission contract, keyed by durable
(run, task, attempt) identity. Only the separate versioned workflow admission
endpoint may enable native command leaves; legacy command POST remains terminal.
The Core supervisor is the single OwnedTask custodian across ticks, reconnects
and HTTP disconnects. Engine handles are identity references, never process owners.
Preserve declaration pinning, owner/workspace binding, confirmation, trusted
Manual/Schedule origin, payload privacy and per-service custody exclusion.
Handler/provider/interpreter/commandline and Broker materialization remain unsupported.
Initial cooperative families allow only serial/skip-if-running concurrency, with
one in-flight leaf per run and recurrence after a confirmed final result. Explicit
allow-parallel admission is unsupported; existing v1/v2 policy support is unchanged.
Initial versioned workflow request params must be empty; request payload and
payloadRef are explicitly unsupported pending the private workflow-input slice
in #2278/#2280. Validated declarative step params retain their existing policy;
caller actor/source IDs never become identity, policy or scheduler authority.


## PEND-1 · Final outcomes govern dependencies

Durably claim each task before start. Bound start/poll/request-cancel work; a
pending owner leaves the task Running and cannot satisfy dependent steps, finish
an aggregate run or trigger its successor. Poll the same identity without repeat
launch. Authorize current expanded declarations before each dispatch and recheck
immediately before process execution. Current authority loss requests cleanup;
it cannot silently advance or abandon the single custody owner.

## CANCEL-1 · Intent, confirmation and unknown result

A durable family cancellation tombstone prevents new effects and recurrence.
Pending tasks may cancel without effects; running cancellation requests the
existing owner's cancellation and waits for authoritative descendant teardown,
pipe EOF and custodian completion. Persist confirmed cancellation distinctly
from an unknown result. Lost ownership, ambiguous cleanup, interrupted claim or
restart never becomes success, confirmed cancellation or retry authorization.
Keep unknown service custody blocked until explicit supported reconciliation;
no automatic adoption, replay or guessed outcome.

## STATE-1 · Version fence and policy

Cooperative admission alone upgrades the ledger to v3; v1/v2 semantics and
fingerprints stay unchanged. New fields/statuses are closed and bounded. Previous
full readers refuse v3 and the linked native action epoch before effects. Claims,
cooperative identity and final outcomes persist with actual owner records under
existing custody; cross-ledger interruption stays unknown rather than claiming
transactional success. Existing cancellation tombstones, family overlap policies
and capacity bounds remain enforced. Retry requires explicit task opt-in and a
proved definite failure; unknown results and cancellation are never retryable.
A closed cooperative epoch is anchored in both the v3 workflow ledger and the
native command owner before process effects. Include it in task identity; a
missing/recreated workflow ledger cannot reuse old run IDs or project a former
terminal result. Native command document v2 records the optional cooperative
epoch; ordinary direct-command v1 documents remain unchanged until that explicit
binding. The native owner also keeps at most 128 closed cooperative task claims
(epoch/run/task/attempt plus owner/action identity), persisted before each leaf
effect. Ledger recovery must retain coverage of every native claim; a same-epoch
partial rollback cannot forget effect identities and reuse task IDs. Capacity
refuses before effects; no raw payload or process output enters this coverage.
Missing/mismatched anchored sources, forgotten claims and interrupted cross-ledger
binding refuse new effects; no implicit recreation, success projection or adoption.
Rollback restores an actual complete pre-migration snapshot as tracked in #2287;
never strip epoch/version fields from newer state.

## SEQ-1 · Bounded staged integration

#2309 owns process primitives; #2340 owns command handles and terminal HTTP;
#2251/#2279 supply the guarded workflow and calendar engine baseline. Independent
staged interfaces, fixtures and proofs may proceed while gates run. Canonical
shared wiring follows actual prerequisite landing and exact integration review.
No release, deployment, live state or unrestricted command authority is implied.

## PROOF-1 · Real automated evidence

Prove a real pinned command chain waits for process completion before its next
effect, while the supervisor serves unrelated requests. Prove polling/replay does
not repeat effects; running cancellation removes real descendants before terminal
cancelled, and pending cancellation performs no effect. Hard owner loss/restart
must persist unknown outcome, refuse duplicate dispatch and preserve custody
exclusion. Exercise current declaration revocation, role/owner denials, bounded
capacity and private projection. Actual old readers must refuse new ledger/epoch;
a restored pre-migration snapshot must reopen. Preserve all synchronous engine,
calendar, terminal HTTP, lifecycle and guarded SDK suites. Applicable Linux and
Windows gates, distinct review, normal eligible merge, postmerge proof and clean
issue/worktree closure remain required; staged proof is not public qualification.
