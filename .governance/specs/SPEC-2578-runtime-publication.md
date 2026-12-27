# Development · #2578 · Stopped history publication

## R1 · Generated rollback only
Under #2287 and #2573 keep the settled snapshot, audit, catalog, source
and custody checks. Never expose a partial previous-reader runtime.json.
Stage privately, verify exact contents, sync even after interruption, and
publish without replacement on Linux and Windows. Reject unknown, incomplete,
linked or changed stages and occupied destinations. Never delete a conflict.

## R2 · Acceptance
Kill the exporter before publication and verify absence of the final file,
lease exclusion and unchanged journal. Refuse a partial stage, altered bytes,
links and an occupied output. Resume the intact stage, test actual previous
readers and retain existing broader migration refusals. Host evidence is
separate. No live inputs, workspace adoption or release.
