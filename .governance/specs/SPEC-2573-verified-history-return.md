# Development · #2573 · Verified stopped history return

## H1 · Existing generated return only
Under #2287 and #2548 retain the one-service disposable reader, exact catalog
and generation, no owners and no pending action. Before exporting verify the
accepted history against the complete native audit chain under the same lease.
Reject any short recent window, missing event, revision mismatch, failed or
unknown action, inconsistent launch count, wrong identity or incomplete cycle.
Allow only start, zero or more restarts, then stop, repeated one or more times.
Preserve ordered actions. Never infer PID, generation, timing, credentials,
production workspace access, format adoption or authority to restore.

## H2 · Rehearsal
Exercise old reader and parser on a separate generated copy after a real
native gateway reopen, multiple complete cycles and an intervening restart.
Prove tamper, partial history, stale generation, drift, duplicate export
and active owner refusal. Keep unmapped writes blocking full restoration.
