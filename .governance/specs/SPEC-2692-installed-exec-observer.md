# SPEC-2692 — bounded Linux executable observation

Active under #2692 and SPEC-2384 Q1–Q2. This is a source-rehearsal observation primitive, not qualification.

## O1. Custody and identity

On Linux launch only a generated, caller-owned process as a new tracee; never attach to an existing PID. Trace its descendants through fork, vfork, clone and exec until every traced task exits. Apply inherited restrictions for unsupported clone modes and fail closed if those restrictions cannot be installed. At each successful exec stop hash `/proc/<tid>/exe` while the task is stopped; compare to independently supplied SHA-256 pins classified as product or managed fixture. Refuse any unknown image, including interpreter or absolute-path fallback, missing required product image, unavailable tracing, incomplete capture, timeout or abnormal teardown. The controller itself is outside the traced tree. Pins and role expectations are caller-supplied and are not derived from the observed executable. Do not retain arguments, environment, credentials or child output. Bound runtime and teardown.

## O2. Evidence and scope

Report only sanitized role, hash, count, status and reason codes. Test real successful executions, short-lived descendants, absolute-path fallback, interpreter and substituted images, absent requirements and unavailable/incomplete tracing. Demonstrate an installed Rust executable with an independent pin. This primitive does not establish complete five-product journeys, another host, publication or release; #2563 must integrate it into each controlled lifecycle and bind archive/source identities and all required observations.
