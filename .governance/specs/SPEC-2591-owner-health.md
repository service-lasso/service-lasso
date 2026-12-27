# Development · #2591 · Health during interactive start

## H1 · Single owner
During interactive launch readiness allow one queued exact public health
read per turn through the live policy worker using current revision and binding.
Keep the first other call pending in FIFO order. No new permissions, mutation
reentry, cached success or larger readiness budget. Stop takes precedence.
On worker failure interrupt the launch, roll back and preserve fail-closed
worker replacement. Existing startup recovery stays separate.

## H2 · Evidence
Use generated Linux services and authenticated interactive starts. Check a
health reply before readiness completes, withheld mutations, ordered retry,
worker loss, shutdown during partial HTTP and retry, and owned teardown.
This does not qualify general concurrency, production timing or promotion.
