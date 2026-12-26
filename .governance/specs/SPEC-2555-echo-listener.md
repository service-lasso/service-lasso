# Development · #2555 · Echo rollback listener readiness

## R1 · Bounded startup
After the previous Echo TUI publishes its own state, wait for a connection
to the local SQLite HTTP listener under the existing startup deadline.
Retry connection refusal only. Stop on child exit, deadline or other errors.
Never retry a sent request or accept partial history.

## R2 · Rehearsal
Exercise delayed availability, early exit and timeout and repeat real
previous, native and returned reads. Require exact row preservation and
successful teardown. Keep failed generated evidence. No live adoption.
