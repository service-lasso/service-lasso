# Development · #2637 · Read committed operator reviews

## R1 · Shared action names
Define a closed list used by the queue writer and the verified readers.
Include record, defer and acknowledge for the queue and mark_read and
set_visibility for Inbox. Only positive committed reviews are valid.
No dynamic names, private keys or metadata. No changes to persisted
spelling, receipt format or authorization.

## R2 · Integrated verification
Under #2250, #2584 and #2634 retain source custody, chain validation,
revision, timestamp, exact reconstructed payload and scope checks. Compare
both fresh and reopened Audit routes with the previous operator projection
after actual queue and Inbox actions. Reject invented actions, failed
reviews, private metadata, altered summaries and broken chains. Keep
unsupported sources unavailable. No release, adoption or migration.
