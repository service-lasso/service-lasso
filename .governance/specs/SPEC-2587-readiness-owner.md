# Development · #2587 · Resumable startup readiness

## R1 · Bounded progress
Under #2268 and #2572, let the existing owner advance one ordered readiness
attempt or partial HTTP response at a time. Retain a single deadline per
attempt and service, bounded 400ms request/connect, 50ms ownership checks,
optional and required semantics. No detached task or mutable global state.
Keep existing production six-second limit and live observations until
supervisor integration has independent responsiveness evidence.

## R2 · Acceptance
Exercise delayed readiness beyond six seconds on a generated extended-budget
owner, waiting cancellation, early exit, partial responses, attempt exhaustion,
deadline retention and current reference comparisons. No new API, cold
install, ownership transfer, public defaults or qualification claims.
