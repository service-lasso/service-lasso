# Development · #2639 · Interactive readiness timing

## W1 · Budget
Under #2268 and #2587 keep six seconds per start without an active
interactive owner. Only supervised interactive launches may extend it.
For each ordered check account for its initial delay, attempt deadlines
and intervals between tries. Optional checks run once. Preserve six
seconds of existing overhead and check arithmetic. Bound the additional
allowance to 450 seconds across the interactive request, including
dependencies. This accommodates the longest checked-in HTTP sequence
(OpenObserve, 180 attempts of 2 seconds and 179 pauses of 500 ms).
Do not grant more on overflow. Timing beyond this bound remains open.

## W2 · Owner
Reuse existing callbacks and pending responses. Require worker liveness
and maintain current health reads, earlier queued work, child-exit checks,
shutdown, dependency rollback and enrollment. Keep live poll limits,
noninteractive startup, updates and reconciliation unchanged. No detached
work, new authority, stored format, promotion or production selection.

## W3 · Automation
Prove exact declared maxima, attempt and optional semantics, expiry,
multiple services and overflow. Exercise a generated launch past six
seconds through the authenticated gateway, serve health while waiting,
check initial and late cancellation and worker loss, and verify no child
survives failure. Run ordered reference, shutdown and rollback regressions.
