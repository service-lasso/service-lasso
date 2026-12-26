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

## J2a · Offline candidate reader

An exact gateway binary shall expose an explicit offline journal probe for an
absolute existing native workspace. Take the existing state and workflow leases
in owner order. Require matched committed state and acceptance, no pending
publication files and a valid operator ledger and workflow ledger under the
same readers used by normal boot. Do not create paths, recover, bind a socket,
emit readiness, invoke policy, or start a service. Fail on missing leases,
unsettled operations or effects, incompatible versions, partial writes and
contention. A bounded response identifies the scope and committed generation
only. No document content or secrets. Test with the real executable, no
credentials, byte comparisons, interrupted writes and competing owners.

This probe supplies necessary evidence for a stopped workspace. It is never a
launch permit. Keep selection fenced pending the exact executable identity,
linked command, doctor, release and trust checks and fresh validation under
the launch owner's lease. Historical binaries lacking the probe are unproven.

## W1 · Windows contention proof
Windows mandatory byte-range locks can deny even the test's file reads.
Initialize the real workflow journal, snapshot every file before taking
each independent owner, retain that owner through the child process exit,
then release it before the full post-exit byte comparison. Require refusal
with no writes on all hosts. Keep product locks and probe behavior unchanged.
