# Development · #2594 · Timeout ordering

## T1 · Durable observer
For #1710 and #2379, keep the generated timeout provider alive until the
consumer has actually returned on the observer's durable unresolved record.
Bind release to this fixture's activation nonce outside observer custody.
Fail closed on absent or unexpected acknowledgment. Do not change product
timers, records, readback or the invalid-initial refusal.

## T2 · Evidence
Delay the isolated observer between activation and timer installation to
reproduce the old failure, then verify both routes against the same delay.
Require actual activation, unresolved identity, eventual channel close and
no consumer terminal. Repeat the normal test and complete diagnostics.

## T3 · Failure custody
Only remove the generated fixture root after complete observer channel readback
and all assertions pass. If setup, activation validation, release or readback
fails, retain the owned root and do not signal a PID or claim process cleanup.
