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

For every failure of an existing `restart_inputs.run` subprocess, both the
aggregate and standalone consumers must report its fixed allowlisted stage and
substage, together with only a closed failure category. Include native tests,
reader/crash, minimum-reader, publication, range, offline, HTTP/client, reference
and Broker invocations; do not infer a stage from subprocess output. Unknown or
malformed labels collapse to `unknown`. Preserve all commands, inputs, deadlines,
nonzero outcomes and existing native case classifications. Focused controls must
exercise each declared stage/substage, subprocess launch, nonzero and timeout,
unknown labels and private-looking inputs. This diagnostic increment does not
explain the earlier unclassified failure or claim it was the same as any later
failure.
