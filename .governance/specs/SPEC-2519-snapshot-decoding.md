# Development · #2519 · Bound snapshot decoding

## S1 · One validation per identical physical payload per recovery
Under #2379 retain the exclusive lease and existing safe reads of state,
accepted head, pending candidates and journal. Reuse only fully validated
byte-identical payloads *within one call*. Different encodings require
independent decoding, schema checks and existing semantic equality.
Retain the final state read for snapshot and commit, fail on changes.
Preserve journal publication phases, all size/shape limits and reader
compatibility. No cross-call cache, new files or schema changes.

## S2 · Proof
Exercise near-capacity documents, equivalent encodings, mismatched,
corrupt and duplicate input, changes across calls, actual recovery kills,
and the real gateway capacity and ordinary operation checks with unchanged
deadlines. Record before/after timings separately from correctness. No
live workspace, publication, deployment or default selection.
