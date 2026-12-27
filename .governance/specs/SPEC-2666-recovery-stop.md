# #2666 · Interrupted desired-service recovery

## R1 · Owner lifecycle
Under #2379 and #2663 deliver the existing stop receiver before desired
service recovery. Keep unobserved constructors and journal admission
unchanged. No mutable runtime access during admission. Require confirmed
teardown, preserve unrelated errors and suppress cancelled readiness.
No new storage, user-facing authority or activation.

## R2 · Real recovery
Kill the gateway after healthy autostart, wait for child exit and reopen
into a stalled probe. Exercise EOF and SIGTERM after the probe is witnessed.
Require bounded shutdown, no ready, released port and workspace, settled
state, retained preference and successful subsequent restart. Retain #2663
uncertain teardown and interactive controls. No live services.
