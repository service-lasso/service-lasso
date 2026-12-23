# Private bounded task output (#2266)

Active SPEC-2202 R3/R5 extension after #2261. A trusted native owner may
request bounded stdout/stderr from its declared short-lived executable to
consume reference Broker CLI leases. Preserve existing run_task and stop
contracts. No new remote command endpoint or ambient executable selection.

Return output only after zero leader exit, confirmed owned-tree teardown,
successful custodian exit and EOF from both capture readers. Bound execution, teardown
and reader-drain grace. Any nonzero exit, timeout, read failure, lost custody
or dropped output fails closed without returning partial bytes. Keep the
output container non-Debug/non-Serialize; do not write values into logs,
receipts, journals or files. Existing process snapshots remain a private pipe.

Prove immediate output completeness, stderr, overflow refusal, failure,
timeout, inherited-pipe descendants and released custody on Linux and Windows.
This is independent of the #2294 protocol phase. Native Core consumer and
rotation integration remains required under #2266 after #2265 landing. No
live data, host trust changes, migration, deployment or publication.
