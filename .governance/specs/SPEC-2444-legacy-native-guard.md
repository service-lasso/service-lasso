# Native workspace exclusion for legacy writers (#2444)

Active under #2379, #2383 and SPEC-2202 R5–R7. This is a transition
guard in the previous writer. No JavaScript dependency in the new runtime.

## G1 · Refusal before writing

Before legacy configuration creates authority, lock, audit or lifecycle
state, inspect the private namespace without opening native content.
A native-state entry, native-instance.json or native-instance.pending.json
of any type is sufficient for refusal. Never follow or replace a redirected
private namespace. Fail closed on inspection errors. Recheck under the
authority lock. Preserve normal legacy creation and contention. No stale
PID inference, lock stealing, adoption or state translation.

## G2 · Evidence

Exercise start, stop, restart, configuration and authority writers on new
private fixtures, same-root aliases, malformed state and redirected entries.
Compare bytes and names, check process and lease continuity, test actual
packaged native gateway, wrapper loss and stopped lifecycle. Compare with
the retained immutable previous writer separately. This does not retrofit
historical binaries or authorize a production switch.
