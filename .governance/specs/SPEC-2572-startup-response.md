# Development · #2572 · HTTP startup deadline

## G1 · Slow response
Under #2268 retain the existing six-second service budget and 400 ms connect,
write and live observation caps. For startup alone allow the HTTP response
to consume the remaining declared attempt time. Recheck owned-child status
at bounded intervals during a slow read. An ownership error or exit ends
startup even for optional checks. No new worker or detached probe.

## G2 · Evidence
Compare delayed success and shorter deadline with the reference. Verify
actual owned startup, timeout rollback, early exit, slow partial response,
no deadline reset and ordered retries under custody. Include the real
fixture in full acceptance. No new endpoint, unbounded wait or adoption.
