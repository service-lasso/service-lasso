# Development · #2801 · Closed restart range failure attribution

## C1 · Test-only observation

Use the existing runtime observer in the generated restart Doctor range test to
retain a bounded, thread-local category for the last known committed restart
phase. If a case expected to succeed reports failure, print only the case number,
a closed last-phase category and the already public status category before the
unchanged assertion. Never emit raw errors, paths, state, credentials or child
output. Do not modify runtime behavior, deadlines, success/refusal checks or
production API.

## C2 · Proof

Cover category mapping and isolation with generated test controls; run the
original test target against a fresh exact candidate in a private namespace.
Retain the hosted failure and both exact-head/develop local passes. Require
independent review and hosted checks. This attribution is not a root-cause or
release qualification claim.
