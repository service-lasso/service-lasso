# Development · #2793 · Migration metadata reference parity

## P1 · Independent generated comparison
The production-format migration rehearsal must use a separate generated reference catalog and workspace to compare initial authenticated metadata, invalid-field responses and unchanged state, valid PATCH and persisted/readback metadata with actual native HTTP operations. Preserve all existing authorization, revision, replay, previous-reader, interruption, cleanup and redaction assertions. No live roots, lifecycle export changes or production execution.

## P2 · Receipt gate and evidence
Only remove the bounded native API metadata parity item from remaining cases after the comparison succeeds. Require the named comparison in the refusal-only receipt; absent, duplicate or malformed evidence must fail validation. Retain the other three gaps and reserved live handover. Verify generated Linux and Windows native trials, negative receipt tests, distinct review and protected delivery.
