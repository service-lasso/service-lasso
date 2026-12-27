# Development · #2616 · Local diagnostics preview

## P1 · Local report
Under #2379, #2466 and #2272, reproduce the diagnostics bundle preview
and CLI text from ordered, locally observed metadata. Carry known paths
only in this local report. Represent sensitive data only by key names,
counts or presence. No log bytes, command, credential, arbitrary output
paths, endpoint changes, filesystem effects or installation. Require
consistent selection, counts, streams, bounded output and unambiguous
relative output names. Refuse dot paths and encoding collisions.

## P2 · Qualification
Compare complete JSON and text with the existing generated-fixture CLI,
including baseline, selected, encoded names, empty output and capped
redacted logs. Verify no bundle writes. Exercise malformed metadata and
collision refusals. Keep the reference CLI in the harness only. The Rust
projection cannot prove acquisition, actual export or installed selection.
