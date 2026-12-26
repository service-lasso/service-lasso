# SPEC-2455 · Immutable registration publisher evidence

Active under SPEC-2202 R5–R7 and #2379. Tracks #2455.

## P1 · Contract and evidence

Enumerate the #2448 registration allowlist, inspect the latest public release, tag ref, commit and unique service.json digest, and run the same immutable registration verifier. Bound acquisition to fixed HTTPS public endpoints. Never use caller URLs, arbitrary repositories, local credentials or execute a publisher artifact. Report stable reasons only, distinguish absence of evidence and verification failures, return a nonzero exit status for any unqualified publisher. Test with deterministic inputs and report the live matrix separately. Publisher changes, publication, and positive live registration remain independently gated.

## P2 · Boundaries

No live customer workspace, mutation of existing releases, promotion, or GA declaration. Preserve previous readers and record exact candidate identity, host, source and unresolved prerequisites.
