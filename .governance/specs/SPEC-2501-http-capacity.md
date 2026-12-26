# Development · #2501 · Native gateway backpressure

## C1 · Connection lifetime

Under #2274, bound user-space HTTP connections to 128 per gateway before
acceptance. Leave further connections to TCP backpressure without spawning
waiting tasks. Keep capacity held through read/write lifetime, including
partial requests and blocked output. Close inactive network I/O after a
bounded interval. Do not change application request limits, permissions or
the supervisor queue. Never extend ownership beyond gateway shutdown.

## C2 · Proof

Test real loopback admission and return of individual slots, idle timeout,
partial headers, stalled output and healthy traffic after disconnect. Exercise
the installed gateway with an isolated service, bounded reads, reconnect and
shutdown while requests are outstanding. Verify ordinary SDK traffic and
existing recovery. No production traffic or synthetic success for host
qualification. Distinct review, signed branch, protected checks and matching
postmerge test required.
