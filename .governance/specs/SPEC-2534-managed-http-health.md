# Development · #2534 · Managed HTTP health diagnostics

## C1 · Observation
Under #2272, #2268 and #2512 preserve the actual owned service HTTP result
for dependency diagnostics. Admit one required declared-port loopback HTTP
check and bounded ordered process checks. Validate declarations first. Use
the same managed check as Core status. No additional request, arbitrary
destination, body, credential, URL or raw error in the public projection.
Never contact an unowned listener to fill a gap. Keep unobserved profiles
explicit. Do not change startup timing, general lifecycle output or roles.

## C2 · Evidence
Use generated managed HTTP fixtures and the reference health evaluator.
Check actual success and wrong status, stop, occupied port, malformed input,
authorization and cleanup. Retain mixed network and endpoint gaps, other
host and release gates. No live adoption or publishing.
