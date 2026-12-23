# Native readiness and launch policy (#2268)

Active under SPEC-2202 R5 and #2252. The reference is the ordered evaluation
in src/runtime/health/waitForReadiness.ts and the aggregate in evaluateHealth.ts.

## A. Readiness

Preserve loopback endpoint reservation and bounded supervisor startup. Apply
per-check startup delay, retry count, interval, timeout and required semantics
to ordered process, TCP and HTTP probes. Optional checks run once and cannot
mask an exited owned child. Reject unsupported declarations before dispatch.
Keep the existing six-second whole-startup ceiling and 400 ms per-probe cap
until nonblocking ownership can support longer declarations. Report that
limitation explicitly. Verify actual process exit, refusal, retry timing and
cleanup under generated private fixtures. Compare ordered decisions against
the TypeScript reference. No ambient inputs or real service state.

## B. Remaining qualification

Separate proofs are needed for full timing, additional probe kinds, hooks,
isolation, interactive terminal and stdin before #2268 closes. Keep unsupported
paths explicit. No live deployment, default switch or release.
