
## SI-21 · Separate weak loader warning from strong failure

The corrected SI-18 x64 run 53108391651 recorded a bounded GLIBC_2.39
message after the owner exited nonzero, but its classifier did not distinguish
weak version warnings from strong missing-version errors. Independently observed
stock 2.35 loaders may emit the weak warning and still exit successfully, so
that receipt does not establish the owner failed because of a missing strong
version. Preserve the receipt and do not infer a cause.

A separately reviewed no-client follow-up may distinguish exact weak-version
warnings from strong missing-version messages in bounded private stderr, retain
other fixed loader and launcher categories, and continue reporting primary,
exit and cleanup observations independently. Test weak-only, strong-only,
mixed and unrecognized messages before any new hosted run. Do not change
product execution, isolation, source pins, process custody, or expose stderr.
