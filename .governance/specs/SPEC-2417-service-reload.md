# SPEC-2417 · Service-scoped reload

Active under #2417, #2413, #2340, #2248 and #2379. SPEC-2202 R5–R7.

## L1 · Availability

Match the v2 service_reload lifecycle binding for an admitted declared reload
on a running service. Keep reload_action_not_declared and service_not_running internal. Map both to the public dependency_blocked status and bind the public definition revision.
Refuse unverifiable executable, permission, input and owner state. Keep fleet
reload and restart separate. No auto-enable based only on declaration presence.

## L2 · Confirmation

Bind service, actor, manifest, executable, live owner, generation, epoch, phrase
and expiry to the original plan. Before dispatch revalidate under native custody.
Use a durable command claim and one actual terminal operation, including failures,
owner interruptions and replay. Never fall back to restart or a generic command.

## L3 · Integration proof

Exercise typed Rust client and direct HTTP with isolated native services, no
Node on runtime PATH. Observe actual retained owner, reload output and replay
once across reopen. Prove missing action, stopped, changed source, lost owner,
wrong phrase/actor and rejected substitution. Keep unsupported paths unqualified.
