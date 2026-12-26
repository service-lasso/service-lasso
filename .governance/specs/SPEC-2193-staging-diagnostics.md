# Bounded staging failure diagnostics (#2193)

Active Development prerequisite for #2302/#2331, under SPEC-002 and the existing
required isolated Linux suite. Existing #2193 records intermittent archive
staging failures whose hosted output names tests but omits the failing boundary.
The cause is unconfirmed; a passing isolated repeat does not identify it.

## Requirements

- **DIAG-1 Closed records.** Attach a fixed staging boundary and safe category to
  failures in the bounded artifact, bundled artifact and version-override cases.
  Distinguish download, integrity, staging, boot and verification. Emit only a
  versioned closed record of literal case/stage/category/assertion identifiers.
  No original error text, raw output, paths, credentials, URLs, environment values,
  archive members or runtime data may enter public diagnostics. Unknown failures
  remain unknown. Never infer a network cause from a test name or a later pass.
  Categories identify the observed operation boundary, not an inferred root
  cause; a client-install failure alone cannot establish an HTTP failure.
- **DIAG-2 Protected assertions.** Preserve every existing assertion, acquisition,
  checksum/pin, boot, timeout, cleanup and required-suite outcome. Mark the exact
  existing archive assertions with fixed identifiers; propagate the original
  thrown object and failure status. Diagnostics are observational and cannot
  supply product authority, an alternate fixture, a new credential source, retry
  policy, skip or acceptance waiver.
- **DIAG-3 Genuine failure proof.** Exercise a real generated malformed archive
  through its actual verifier, and retain the original rejection while exposing
  only its approved classification. Test assertion tagging and malicious/private
  messages, getters, unknown keys/identifiers and lookalike diagnostic records.
- **DIAG-4 CI projection.** The isolated-suite diagnostic reader may print only
  validated closed staging records in addition to its current summary. Raw TAP
  and owning receipts stay private. Use the existing selected-file isolated
  harness for focused reproduction, then the actual required full suite. Record
  controlled, local authentic and hosted outcomes separately.
- **DIAG-5 Investigation and closure.** Bind every observation to source and
  genuine case. Record the first observed failing boundary and exact assertion
  when available. If the intermittent cause is still unobserved, retain that
  limit and keep cause investigation explicit; instrumentation alone is not a
  diagnosed defect. Preserve historical failed runs and normal review/check gates.

## Scope and non-goals

Own new staging diagnostic helpers/tests and narrow observational calls in the
existing release staging libraries, three failing test cases and closed suite
reporter. No publication, promotion, deployment, live data, host trust change,
credential-policy change, restricted historical operator revival, archive format
change or acceptance weakening. Private generated fixtures only. #1716 token
custody and existing release authority remain unchanged.

## Proof plan

Baseline: the current #2302/#2331 required suites failed the named staging cases;
all three genuine cases passed locally after clean npm install/build in a private
HOME with no metadata credential. The hosted summaries reveal no inner cause.

Require closed-parser/privacy tests, genuine malformed-archive rejection,
unchanged complete archive and versioning cases, selected-file isolated harness,
distinct review and current required full-suite checks. On failure, classify the
new observation before another attempt; never repeat without new evidence.
