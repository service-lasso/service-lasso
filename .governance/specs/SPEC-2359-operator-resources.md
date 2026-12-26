# Active · #2359 · Operator resource samples

## RS1 · Authority and scope
GET /api/operator/v2/resource-samples uses stack-runtime authentication, workspace read permission and unique registered service selection (0–25). Preserve stack-runtime unchanged. Never expose process identifiers, command lines, paths, credentials or raw kernel records.

## RS2 · Observations
Report cumulative host CPU times, total and available memory, bounded disk and network counters and an opaque Core epoch. On Linux report root process CPU time and resident memory only for a matching, running managed child in the selected registry, with a per-child epoch. Check custody before and after asynchronous reads. Return null for missing, stopped, replaced or unsupported observations. Rates require compatible consecutive samples. This read grants no management authority.

## RS3 · Evidence
Exercise the HTTP route with a real child, initial and stopped states, replacement, invalid scope, old response shape and denial. Confirm that no private identifiers escape.
