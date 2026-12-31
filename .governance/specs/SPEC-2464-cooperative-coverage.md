# SPEC-2464 · Cooperative workflow claim coverage

Development #2464, #2348 under #2379, #2422, #2340 and #2425.

## C1 · Distinct durable schema and custody

Preserve workflow ledger versions 1 and 2 and retention-only version 3. Admit cooperative execution only using a distinct version 4, with immutable owner and workspace bindings and persisted run/task/attempt claim identity before effects. Current command custody remains the single process owner. A running child remains pending until its actual terminal outcome; cancellation and lost custody must never fabricate completion or permit replay. Preserve synchronous routes and unsupported modes.

## C2 · Cross-ledger coverage and bounded retention

Validate command journal seals, coverage epoch, claims and retained floor evidence against the workflow ledger before recovery or readiness. Retirement may remove only a contiguous prefix of safe settled generated occurrences; never retire live, uncertain, failed or replayable claims. Preserve stable identities, family boundaries, downgrade refusal and pressure limits. Refuse mismatches and ambiguous interrupted effects without mutation or authorization.

## C3 · Proof

Use real owned command effects, mixed families, repeated execution beyond both ledger capacities, cancellation, interrupted retirement, restart and corruption/coverage refusal; check prior readers and retained legacy formats. Retain generated-source, installed package and native-platform evidence separately, use distinct exact-head review, protected checks and postmerge verification. No live migration, release, deployment or automatic rollback selection.

## C4 · Crash observation and refusal isolation

Postmerge #2464: classify any byte-tree difference in the direct owner-loss refusal test using closed, bounded categories without paths or contents. Establish the disposition of fixture-owned process custody with verified held handles before asserting a stable checkpoint and direct refusal. Preserve the unwrapped original scenario as a separate observation where an observer changes execution conditions; report uncertain disposition as failure, never claim cleanup from listener absence alone. Preserve the complete comparison and refusal behavior, all original deadlines, and obtain native Linux and Windows evidence before closure. No live data or process adoption.

A separate generated Linux control must deterministically retain an owned child past listener closure, trigger a controlled fixture-only workspace write, observe its disposition and then prove the real gateway's post-exit refusal preserves the complete tree. Label the controlled write explicitly: it establishes the observation boundary only and cannot attribute earlier hosted changes. Keep the original unwrapped run and genuine subreaper run separate.

## C5 · Verified Windows process-tree boundary

Keep the unchanged direct crash invocation and its original byte comparison. In a separate Windows fixture, create the genuine gateway suspended with the established Popen standard-handle inheritance, assign its returned process handle to an observation-only Job before resuming its original thread, and verify assignment. Demonstrate a live descendant while the listener is open; after the gateway crash and listener closure, retain owned handles and await zero active Job members under the existing bounded deadline before the actual gateway refusal and complete tree comparison. Unknown or failed custody is a failure and retains fixture evidence. No PID adoption, unrelated process access or forced tree termination. The fixture must preserve pipe behavior, original direct trial, and no private paths or identities in diagnostic output. Verify on native Windows with separate review.

Successful observation never terminates the Job. On fixture admission or timeout failure only, a bounded abort may terminate the exclusively owned and verified fixture Job; the trial still fails and retains evidence. Confirm root termination and zero Job membership before closing handles or crediting cleanup. If ownership or termination is uncertain, do not target any process or claim cleanup; preserve the uncertainty within the runner boundary.

C4 direct-checkpoint continuation: retain direct gateway launch and refusal. Before
owner loss, hold the exact active action-custody marker identity and verified
fixture descendant process identities. After the original kill, require those
held processes to have exited and the same marker to contain exactly the retired
empty bytes before the complete-tree baseline. Revalidate marker identity and
contents around the unchanged full-tree comparison. A missing, replaced, dirty,
active, or late-written marker or unrelated tree mutation fails; no mutation is
repaired or retried into success. Use platform-native held process/file handles
without denying marker retirement and keep the original time bounds. Preserve
separate Linux subreaper and Windows Job observations. Generated tests exercise
negative states; native Windows evidence remains required.

On Linux the held active marker is read exactly. On Windows the established
custodian writes and verifies the exact active bytes before spawning the held
fixture; while it is live, require the same held regular-file identity, exact
active length, and a nonblocking exclusive-lock contention result. Do not read
through or bypass the custodian's exclusive byte-range lock. After all held
processes exit, require an exact empty read of the same marker. Preserve the
original file-byte comparison and additionally compare directories and files,
refusing redirected or special entries. Windows behavior requires native proof.

Windows descendant observation also compares held process creation times along
the reported parent chain so a child older than the held parent is refused;
Toolhelp parent IDs alone do not establish a current parent lifetime. This is
bounded fixture observation and does not grant authority over any process.
