# Development · #2590 · Stop pending readiness

## S1 · One runtime owner
Under #2587, transfer the gateway actor's existing shutdown receiver to the
same single runtime for the actor lifetime. Latch owner shutdown once seen.
Check before launching, during readiness turns, and at normal actor shutdown.
Do not signal by stored PID, skip rollback, or bypass audit or final cleanup.
No new authority, public HTTP or MCP command, default, longer deadline or persistent state.

## S2 · Evidence
Drive an actual stalled HTTP response header and a retry delay after successful owner startup.
Request stdin EOF and SIGTERM after a fixture witnesses the probe. Require
timely successful exit, listener release, reacquired workspace and absence of
a desired restart. Keep pre-ready recovery and other-request responsiveness
as separate gates.
