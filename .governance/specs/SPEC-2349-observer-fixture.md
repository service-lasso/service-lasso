# SPEC-2349 · Deterministic provider observer fixture

Active · Development · #2349 under #2202 · SPEC-002 AC-4BY.2

## OBS-1 · Preserve real unresolved and terminal custody

The isolated test provider must remain alive until the test has read and
validated the real observer's immutable unresolved receipt. Replace the
successful 200ms timed exit with an explicit test-owned release gate. A separate
bounded safety deadline must produce a different failing exit code, never the
expected exit7. Keep production observer code and its40ms deadline unchanged.
Keep existing receipt waits, native PID/birth witness, plan/activation bindings,
immutable unresolved document and exact provider/pipe terminal assertions.

## OBS-2 · Scheduling variation without synthetic evidence

Exercise normal execution and a POSIX-only delayed observer using a signal on
only the test's spawned observer process. Keep the real provider and observer
custody flow; never fabricate a receipt, process witness or close event. The
provider must not exit just because the observer or test reader ran late.
Windows retains the portable normal/fast-exit cases; the POSIX pause is not
Windows execution evidence. Repeat both supported scenarios under stress.

## OBS-3 · Bounded owned fixture cleanup

Register observation of the spawned observer's close immediately, not after its
exit may already have occurred. Release the owned fixture on failure, resume any
paused observer, and confirm both real provider terminal receipt and observer
exit before deleting a successful fixture. Retain failed or unconfirmed fixture
evidence with its exact directory. The observer continues to own its provider
and pipes; no bare-PID adoption or foreign-process termination is permitted.

## Delivery boundary

Change only the protected fixture test, this spec and the backlog mapping.
Project intent already binds AC-4BY.2 custody; no production or native validator,
protected ROOT/operator, timeout relaxation, live credentials, release,
deployment or semantic-adoption change is authorized. Distinct review must
verify preserved assertions and deterministic normal/delayed stress evidence.
