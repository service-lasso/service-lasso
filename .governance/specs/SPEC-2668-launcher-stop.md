# Development · #2668 · Installed launcher shutdown

## L1 · Actual invocation
Under #2379, #2663 and #2666 verify the pinned Linux x64 archive before
running the canonical foreground start in an isolated workspace with empty
PATH. Set autostart only through confirmed operator v2 HTTP and verify
readback. Exercise EOF and SIGTERM to the launcher after observing an
actual stalled service probe. No new product permissions or state writes
by the harness. Use the external process fixture separately.

## L2 · Evidence
Require prompt shutdown without successful readiness, released gateway
and service, usable command custody, unchanged preference and a confirmed
launch-local opt-out followed by clean stop. Reject missing, late or
substituted proof. Retain failed evidence without secrets. No production
switch or credit for other targets.
