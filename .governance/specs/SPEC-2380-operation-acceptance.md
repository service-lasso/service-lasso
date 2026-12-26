# SPEC-2380 · Native operation acceptance

Active · Development · #2380, #2250 and #2379

## OP1 · Verifiable execution

Use the same isolated binary target for lifecycle and gateway tests. Require
each exact named Rust case to pass once. Empty selections, ignored cases,
duplicates, a failing process and incomplete SDK observations must fail.
Prove archive reopen, corruption refusal, sealed history, capacity limits and
operation replay. Preserve the existing full gateway regression run and SDK
redaction check. Only a completed SDK run may supply cancellation, owner loss
and install replay observations from #2293. A focused audit never qualifies
the full gate.

## OP2 · Integration

Run from the unattended controller with no existing services, credentials
or live workspace. Require the complete set of observed cases plus an explicit
empty remaining list. Do not add synthetic pass rows for missing journeys.
Validate negative receipts and a real combined run. Preserve a failed gate
when the #2293 receipt producer is absent. No release or live adoption.
