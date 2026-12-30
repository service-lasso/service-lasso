# SPEC-2750 · Closed native restart failure classification

Development #2750, under SPEC-2440 and #2379. A hosted native restart-doctor
stage failed without an individual case identity; its cause remains unknown.

When the existing locked native restart-doctor test command fails, report only a
closed classification: known failed case names from a fixed allowlist, or
build/runner/unknown when no known case can be established. Bound parsing and
output; never expose subprocess output, fixture state, paths, identifiers or
arbitrary text. Preserve the original nonzero outcome, commands, deadlines,
reader and crash controls, native effect proofs and qualification criteria.
The aggregate and standalone consumers must both retain the closed category.
Unit-test known, unknown, malformed, excessive and private-looking outputs.
Passing diagnostics cannot establish the historical failure's cause or close
#2750 without directly attributable evidence.
