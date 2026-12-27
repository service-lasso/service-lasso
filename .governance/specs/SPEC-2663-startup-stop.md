# #2663 · Shutdown during gateway startup

## G1 · Single owner before readiness
Under #2379 and #2590 transfer the existing stop receiver to the same
opened runtime before explicit prepared checkout and autostart. Respect
latched shutdown before startup and before reporting readiness.
Stop children, preserve startup preferences and never report successful
cleanup on uncertainty. No new receiver, authority, timing allowance
or state format. Earlier Runtime construction remains a separate gate.

## G2 · Generated evidence
Exercise EOF and SIGTERM after a real Linux managed child receives
a stalled startup HTTP health probe. Require bounded exit, no ready event,
release of the service port and workspace, and preservation of settings.
Check normal startup and interactive cancellation too. No live cutover.
