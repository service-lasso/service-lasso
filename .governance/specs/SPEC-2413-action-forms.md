# SPEC-2413 · Native action and setup forms

Active under #2413, #2278, #2340, #2207 and #2379, SPEC-2202 R5–R7.

## A1 · Current declarations and typed grants

Read only admitted service declarations and current supervisor state. Match
the reference v2 action and setup forms, including the 128-entry limit,
bounded public text, denied grants, expected revisions and unsupported
required payloads. Never publish argv, commands, paths, payload bytes, raw
selectors, env, unverified permission strings or private values. Do not
invent setup history. Keep unsupported profiles and unavailable sources
unexecutable. Preserve v1 payload contracts separately.

## A2 · Guarded dispatch

Only the supervisor may bind an exact action or step to a fresh preview.
Verify the authenticated actor, authority, model epoch, generation, current
definition, executable digest, invocation mode and service state at use.
Accept only the typed v2 inputs. The reference supports no v2 action payload
and requires empty setup values and both flags false. Use the native setup
executor and #2340 command custody, never a shell or JavaScript adapter.
Persist a claim before launch. Track actual completion, cancellation,
unknown outcomes, replay, disconnect and restart without duplicate effects.

## A3 · Evidence

Compare both public form families with unchanged reference functions.
Exercise real HTTP and the typed Rust client against private generated
services, including denied input, stale authority and stopped/restarted
owners. Require real effects and terminal receipts. Keep incomplete
platform, provider, permission and installed-client paths unqualified.
