# SPEC-2461 · Scheduled command payload references

Active under #2461, SPEC-2381 S2, SPEC-2278 PAY-1 and SPEC-2202 R5–R7.
Requires cooperative ownership #2348 and the command boundary #2340.

## P1 · Semantics
Admit a stored payload reference only on the declared, confirmed, direct
scheduled command. Reject nested container propagation, missing references,
incompatible declarations, unsupported request fields, stale owner and
mutated inputs. Parameters are distinct from payloads. Preserve manual and
no-reference workflows. Compare the reference action request and metadata.

## P2 · Custody
Use the service's private run directory. Never send private payload bytes to
the policy worker, logs, ordinary responses, or workflow journal. Persist
only the safe reference identifier and owner-computed binding. Revalidate
the launch material at dispatch against the original binding before spawning.
Earlier readers must refuse a new active contract before executing effects.
Keep retry, confirmation, recurrence, cancellation and uncertain outcomes
under the existing owner. Do not re-dispatch an uncertain result.

## P3 · Proof
Run generated isolated services under the native gateway. Exercise positive
and refused declarations, mismatch and path failures, source changes before
dispatch and across restart, no-repeat recovery, earlier-reader refusal and
private-output checks. No production mutation or readiness claim.
