# Scheduled command and handler admission

Active under #2472, #2381 S2–S3, #2251, #2279 and #2379.

## R1 · Admission
A current authorized native workflow owner can confirm a direct command
or handler with an enabled schedule and no payload reference. Require a
known schedule, exact declared parameters, supported permissions, literal
pinned execution and current definition checks on each occurrence. Retain
strict private schema, required payload and reference rules. No implicit
lifecycle, shell or arbitrary executable grants. The external single-shot
route remains separate. Never infer a source from user input.

## R2 · Continuity
Bind the declared workflow and schedule IDs in child metadata. Reuse command
claims and coverage. Retain the pending slot, skip overlapping work, reject
a changed or incompatible manifest, cancel durably, never repeat after restart.
Keep older nested workflow meanings unchanged. Fence incompatible readers.

## R3 · Evidence
Use real pinned command and handler children without a payload. Verify
positive and negative admission, exact environment, effects, replay,
recurrence, cancellation and restart. Combine with the private reference,
external delivery, supported permission and time-zone tests before changing
any qualified scheduling receipt. Preserve all other automation blockers.
