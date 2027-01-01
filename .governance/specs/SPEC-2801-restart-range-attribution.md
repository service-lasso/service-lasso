# Development · #2801 · Closed restart range failure attribution

## C1 · Test-only observation (unchanged scope)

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

## C3 · Preserve the selected endpoint reservations

Independent generated Linux controls observed intermittent OS 98 at the
process layer's second bind, after Core released its own selected listeners;
serial controls did not reproduce it. Preserve those observations without
claiming a universal cause. For Core-owned launches, transfer the existing
held TCP listeners into process startup instead of dropping and rebinding them.
Validate their exact ordered socket addresses against the declared LaunchSpec,
including rejecting missing, extra, duplicate, wildcard-mismatched or changed
reservations, before any child effect. Hold them through custodian creation and
release at the existing service-launch handoff. Existing process callers that
do not provide held listeners retain their collision checks. Terminal-only
launches retain their no-port contract. No public request may select or forge
a reservation, and no endpoint selection/readiness or failure gate is relaxed.
The subsequent handoff to an ordinary service listener is not claimed atomic.

## C4 · Reservation transfer proof

Use generated listeners to prove an exact ordered match can cross the Core to
process boundary without a second bind, while reversed/missing/extra or
otherwise mismatched listeners fail before spawning. Retain collision refusal
for existing process callers and all original restart, port selection,
readiness, owned-process and rollback assertions. Reproduce the original
parallel test differential and run focused Core/process plus broad regressions
and strict lint. Independently review and require native host checks; no result
qualifies release or establishes universal elimination of later bind races.
