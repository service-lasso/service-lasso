# Legacy supervision quiescence reliability (#2458)

Development under SPEC-002 AC-4BH, #2379 and related #2226.

## Q1 · Finalizer-before-cleanup

A supervision decision persisted as scheduled is not evidence that its timer has
registered or that asynchronous managed finalization has stopped writing. Test
cleanup must await actual managed finalization, then cancel the registered restart
and settle any active restart, before resetting state or removing owned fixtures.
Keep all existing behavioral assertions, convergence budgets and required hosts.
Do not replace ownership proof with sleeps, broad process cleanup or retries.

## W1 · Restart containment

Investigate the Windows API restart cleanup-stop500 independently. Preserve the
existing replacement ownership, containment refusal and successful stop assertions.
Capture closed status/code/phase diagnostics, never raw commands or credentials.
Do not classify a failure as transient without host evidence.

## W2 · Finalizer fixture readiness

Investigate the separate Windows managed-process startup deadline failure. Preserve
its existing startup budget, ownership release and pending-finalizer assertions.
Coordinate #2226 acknowledgement containment and avoid conflating its older failure
with these new cases. Real hosted Windows proof is required before a Windows PASS.

## P1 · Proof and delivery

Capture baseline signatures, repeat focused Linux tests, then run the affected
Linux suite and required hosted Windows lanes. No deadline increases, skipped or
weakened assertions, gate bypass, release or production execution. Own only the two
focused test files, scoped workflow tests and mapped governance unless a distinct
product defect is reviewed and explicitly added to scope.

Isolated fix/2458-supervision-quiescence begins at develop5668cd22 in wt/core-2458.
Other retained worktrees and shared build output are read-only to this slice.

## First proof checkpoint

Baseline build passed; 12 focused Linux backoff runs passed (no local failure
reproduction). Source inspection confirms recordSupervisionDecision writes the
scheduled state before awaiting recovery-history persistence and registering the
timer. The existing backoff fixture now awaits finalization, then cancels the
registered timer and asserts no claim/timer/active restart remains before reset
and removal. All prior timing and behavior assertions stay unchanged.

Thirty focused Linux runs and the affected two-file suite pass: 73 passed,
32 existing host-specific skips, no failures. Logs /tmp/sl-2458-linux-baseline.log,
/tmp/sl-2458-linux-fixed.log and /tmp/sl-2458-linux-full.log.

Windows W1 baseline is cleanup stop500 with no closed stop diagnostic. The test
HTTP helper now also records closed stop/restart failures without raw API text or
a stale start trace on stop. W2 baseline is a real initial_tree_inspection30s
deadline after53 attempts/52 retries, last descendant_command_partial_copy;
native helper spawned/exited/closed but result not completed. These signatures
remain independently unresolved; no source fix or Windows pass is claimed.
Completed job logs are /tmp/sl-2458-windows-{containment,finalizer}-baseline.log.

The existing full lifecycle host gate remains intact. An additional bounded
Linux/Windows lane repeats the backoff, W1, W2 and related #2226 case three times,
stopping at the first failure rather than retrying it away. Actual hosted proof,
independent review and normal protected delivery remain pending.
