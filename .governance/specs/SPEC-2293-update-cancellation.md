# Cancellable accepted update operations (#2293)

Active SPEC-2202 R5 / #2250 / #2249 extension. Only guarded check and
download support safe cancellation in the reference. Accept them into
a durable actor-bound pre-dispatch state. Reserve the confirmed request
before returning a redacted operation reference. A matching cancellation
must be persisted before success and must prevent dispatch. Another role
or actor cannot inspect or cancel it. Completed and already cancelled
requests are too late. Exact replay never repeats work.

Require the same worker epoch, runtime generation, current declarations,
valid policy and binding at dispatch. On owner loss cancel unclaimed work,
and classify any already claimed invocation with unknown results as
ambiguous. Never resume it automatically. Use the real SDK to exercise
accepted, cancelled, replayed, completed, interrupted and denied cases.
This issue depends on the authenticated update path from #2260. Local
combined proofs must be repeated on the integrated branch before landing.

## C1 · Receipt and execution boundaries

Persist queued metadata before returning the existing accepted MCP schema.
Permit one reserved check or download at a time, with a bounded cancellation
window. The supervisor owns dispatch and cancellation in the same actor.
Reauthorize the sanitized request with the same policy epoch and binding,
require the admitted generation and inventory digest, validate the release
plan again, persist the claim, and dispatch once. Retain no credentials or
confirmation material in the ledger. On stale authority cancel unclaimed
work. Report terminal cancellation only after a successful durable write.

## C2 · Unattended proof

Use actual isolated SDK calls to prove cancellation of check and download,
cross-role refusal, idempotency, owner loss before dispatch, no staged
effects after cancellation, explicit final readback and replay of install.
Use the same binary with no external identity or preexisting installation.
