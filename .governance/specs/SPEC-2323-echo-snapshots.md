# Echo runtime snapshot custody (#2323)

Active child of #2285 under SPEC-2202 R5–R7. The pinned Linux Echo
state.json is a process-generated observation. Its PID, paths, environment,
event details and child records cannot become launch or rollback authority.

1. In the generated rehearsal only, require the stopped workspace lease,
   closed source location, private backup directory and bounded regular files.
   Validate the pinned schema and preserve exact retired bytes create-only.
   Refuse redirects, conflicting history, malformed inputs and active custody.
2. Verify both the legacy and native captures independently. Native startup
   and the returned owner must each generate a new snapshot without inheriting
   a retired PID, environment or write path. Keep SQLite history independently
   checked by #2285. Never expose private values in a receipt.
3. Run unattended with the pinned producer and generated marker. Exercise
   repeats, refusal and previous-reader recovery on the integrated #2292
   controller before landing. No live workspace or production cutover.
