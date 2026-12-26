# Active · #2361 · Native operator resource samples

## NR1 · Read policy
Expose GET /api/operator/v2/resource-samples under native Admin and Observer roles. Require a successful read-only worker decision and revalidate the verb, role and 0–25 unique inventory IDs at the owning gateway. No effect, process identifiers, paths, secrets or unfiltered status crosses this projection.

## NR2 · Host and root counters
Report the #2359 counter schema from Linux kernel host observations and native service roots bracketed by matching running custody observations. Use an opaque per-gateway epoch, independent process epochs and monotonic sample time. Missing ownership or readings yield null. Unsupported hosts return an explicit unavailable response. No changes to ownership, lifecycle, auth or trust.

## NR3 · Verification
Use a real gateway, worker and supervised service for denied, malformed, stopped and running cases. Verify bounded output and the Rust TUI decoder. No release.
