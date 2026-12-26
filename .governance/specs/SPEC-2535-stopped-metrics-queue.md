# Development · #2535 · Stopped lifecycle, queue and metrics

## C1 · Offline candidate reader
Extend #2425 v4 under #2467 and #2379 without changing previous flags.
Require a committed stopped lifecycle, no outstanding intent or owned PID,
a valid terminal queue when present, and exact linkage to settled metrics.
Fail on unresolved attempts, current processes, unknown or orphan history.
Do not recover data, publish, open a listener or authorize selection.

## C2 · Evidence
Use generated real populated state under exclusive custody. Compare bytes
before and after inspections, test an older reader, malformed queue,
stale or missing epoch, unfinished metrics and live refusal. Report only
bounded scope and generation. Keep other journals, protected enrollment,
cross-host checks, acceptance and owner adoption distinct.
