# Managed update lifecycle authority (#2395)

Development staging under #2385, #2379 and SPEC-2202 R5–R7. This document is a
proposed authority contract for distinct coordinator review before runtime work;
it grants no execution or semantic adoption authority by itself.

## Current boundary

The Updates MCP role can check/download/install one selected service, but cannot
start or stop it. The Lifecycle role and RuntimeAdmin have different guarded
tools. An Updates confirmation cannot silently become lifecycle permission.
HTTP Admin can invoke lifecycle actions, but an ordinary update confirmation
does not state that a running service will stop and restart. Force continues to
override mode/window only. #2385 refuses live/desired/retry owners and hooks.

## Proposed bounded contract for review

- MA1: Support a single explicit managed-update operation only for HTTP Admin,
  with a separate preview/confirmation binding both the requested release and
  stop/restart effects. The initial slice does not extend the Updates MCP role.
  Ordinary update install retains its existing stopped-only contract.
- MA2: Preflight must prove the target has no dependencies or dependents, no
  hooks and no retry or pending owner transition. Return the exact single target
  and effects in the public preview. Reject ambiguous custody before stopping.
  No force option permits switching a selection while a process remains live.
- MA3: Bind actor/client/credential, native generation, declaration identity,
  candidate receipt content, prior receipt content and current process lifetime
  into the confirmation. Revocation, actor rotation, owner loss or drift refuses
  unclaimed execution. Do not accept a PID or executable from the caller.
- MA4: Persist a separate bounded closed operation record before stopping,
  including a private process-lifetime binding and phase. Stop only the owned
  target through the existing custodian; require actual confirmed exit before
  installing. Recheck Broker readiness and declarations before every effect.
- MA5: Start the new verified selection only when restart was explicitly
  confirmed. On launch/readiness failure, confirm the new process has exited,
  restore the verified prior selection using #2385, then restore the explicitly
  approved prior running state. If custody cannot be proved, stop with a durable
  refused/interrupted result rather than guessing or starting a duplicate.
- MA6: Persist lifecycle phases, selected release, audit and Inbox outcomes with
  existing workspace transactions. Restart must reconcile each phase by actual
  custodian/process-lifetime evidence. A stored success flag alone is insufficient.
  Replayed operation keys return the original result without repeating effects.

## Remaining boundaries

Dependency/dependent stop-start, arbitrary pre/post/rollback/failure hooks and
forced live replacement remain refused. Their authority and secret/path binding
require separate reviewed contracts. No release, deployment or live-state test
is authorized by this staging work.

## Acceptance and proof obligations

Use generated isolated catalog services with real native process custodians.
Prove denied roles, missing/changed confirmation, dependency/hook refusal,
candidate drift, changed process lifetime, force limits and actor rotation have
no effects. Positive proof must record distinct old/new process identities,
actual old exit before selection change, new readiness, failed new launch and
restored prior identity. Kill the owner at every durable phase and reopen;
verify no duplicate process and truthful persisted outcomes. Exercise actual
HTTP preview/execute/replay and the prior stopped-only HTTP/MCP matrix. Compare
the allowed policy with the actual reference, distinguishing intentionally
refused broader reference orchestration. Windows and hosted evidence remain
unqualified until their actual backends run.

## Staged implementation

The coordinator approved MA1–MA6 at signed `91e7c280` for isolated development,
requiring intent and rollback capacity before stopping, uncertain/failed
distinction, both process identities and changed-receipt denial.

The native controller and separate Admin HTTP confirmation modules are staged
without exports or production wiring until #2385 and #2300 land. Disposable
composition of their reviewed candidates compiles. Six native tests pass in that
composition: actual old/new process replacement, replay without another process,
coherent candidate receipt alteration refusal before stop, near-quota workspace
refusal before stop, failed new launch with verified prior running restoration,
and actual child kills/reopen at six durable phases. Uncertain phases do not
relaunch. The helper child test is included in that six-test total.

The 256KiB native workspace quota is checked against the actual projected ledger
with conservative 64KiB reserved for bounded one-target rollback, snapshot,
audit and notification growth, in addition to four Inbox facts. Initial staging
tests caught and corrected an impossible whole-quota reservation and a filler
fixture that violated native string bounds. These failures are not passing
evidence. Real HTTP role/confirmation and integrated dependency proofs remain
pending at that initial stage. No PR or completion claim is recorded at this staging head.

The next staged controller revision uses only the target's existing custody lock
when confirming teardown; it must not wait on or touch unrelated live services.
Nine native composition tests now pass, including unchanged unrelated live PID
during rollback, known stopped failure persisted as `failed`, six interrupted
phases persisted as `uncertain`, explicit no-restart after mode override, both
process identities and changed-receipt/near-quota refusals. Strict API Clippy
passes. Actual generated HTTP preview/execute/replay/reopen, role refusal,
ordinary live-force refusal and credential-rotation denial pass. HTTP fixture
setup failures (disabled target, wrong expected status for MCP credentials on
HTTP) were retained and corrected before the passing run.

All of these remain disposable composition evidence, not integrated candidate
proof. Own-branch modules remain unexported until the two dependencies land.
The native proof source is staged under `rust/core/tests/fixtures/managed_update.rs`
so Cargo does not run dependency-requiring tests before integration. The actual
HTTP journey is staged at `rust/acceptance/managed-update.mjs`; workflow invocation
and production module exports are deferred together. Their passing composition
commands are `cargo test --manifest-path rust/core/Cargo.toml --locked --test
managed_update` and `node rust/acceptance/managed-update.mjs <isolated-bin>`.
The HTTP proof includes credential rotation after durable replay/reopen.
The final staged matrix has ten native tests, adding dependency/dependent and
hook-declaration-drift denials, plus typed force/restart options. Both Core and
API strict all-target Clippy pass. Uncertain outcomes report `restarted: null`,
preserving lack of knowledge about an interrupted process rather than asserting
that no restart occurred. The ten tests and real HTTP journey passed again after
that adjustment.

Intermediate review identified a post-intent/pre-stop guard failure leaving the
old owner live and the operation prepared. The controller now retains private
owned PID/launch-lifetime evidence, restores original desired/unsuspended intent
only when the same owned process is still proven, and commits `refused`; otherwise
it records `uncertain` without retrying effects. Local refusal audit writes use
the common state-recording implementation, while normal public effect recording
retains its Broker guard. Replay reads committed workspace records, refuses
nonterminal or blocked owners and does not reexecute uncertain outcomes.

Twelve native tests and the real HTTP journey pass after this fix. Controlled
declaration drift after durable `managed_prepared` proves unchanged old PID,
restored intent and a subsequent valid preview. A real final-commit write failure
after CandidateSynced proves same-process replay cannot expose in-memory success;
reopen records uncertain and does not relaunch. This is controlled I/O failure
evidence, not a claim about exhausting the host filesystem.

Linux API CI and the Linux acceptance controller invoke the real Admin managed
journey with an explicit path trigger. The Core workflow already runs all native
tests on Linux and Windows; moving the staged test source into its active target
is part of final wiring. Neither an unwired module nor a skipped backend is a
passing integrated proof. Full composition regression after the review fixes
passed84 Core tests (2 existing external-evidence tests ignored), all25 API tests,
the existing guarded MCP suite and actual prior-gateway update HTTP proof.
The Admin preview explicitly lists conditional restoration of the verified prior
selection and, when restart was requested, restarting that prior selection. The
actual HTTP proof checks this complete possible-effect list before confirming.
The durable uncertain-operation record independently fences fresh automatic
startup on every open, even if ordinary lifecycle cleanup cleared suspension
flags. Later explicitly established desired intent retains normal resumption.
The final-write-failure proof now enables autostart on a generated declaration,
clears lifecycle suspension through a controlled metadata edit, reopens and
proves automatic startup still does not relaunch the unresolved update target.

## Current composed authority and settlement checkpoint

Disposable composition with the reviewed #2379 owner, #2475 browser fences and
#2416 Doctor now passes14 native tests and the real managed HTTP journey. The
HTTP proof holds actual policy decisions across completed browser logout for
both preview and execute, refuses peer plans and proves unchanged prior owner,
launch lifetime and desired intent. It retains ordinary direct Admin success,
replay/reopen, credential rotation, receipt drift and role denials.

The HTTP adapter requires an explicit current-authority callback. The native
checked entry rechecks it before stop, installation, replacement launch and any
prior-selection restoration/restart. Native phase-fault proof revokes at durable
prepared/stopped/installed/restarting boundaries: prepared refusal retains the
original owner; later refusal stays stopped without ungranted restoration. Loss
at final observation does not prevent committing the already observed success.
Terminal observation bookkeeping no longer requires a fresh Broker effect probe.
It cannot authorize another process or selection change.

Managed preflight refuses occupied command or Doctor custody. Real held owners
prove unchanged prior managed PID, then normal eligibility after owned drain. A
private Doctor occupancy getter is part of the reviewed integration delta, not
a public grant. Shared module exports, journal loading/recovery, facade wiring
and that getter remain deferred to the combined dependency integration.

Evidence: /tmp/sl-2395-integrated-native3.log (14 passed),
/tmp/sl-2395-integrated-http2.log and strict all-target API Clippy at
/tmp/sl-2395-integrated-clippy2.log. This is staged Linux evidence. Actual Broker
loss after a managed lifecycle effect still needs its own composed proof; the
phase-authority test is not that missing peer-loss proof. Hosted Windows and
normal protected delivery remain outstanding. No implicit restart Doctor hook
from #2440 is admitted by this update contract.

Intermediate integration review required late checks after potentially expensive
Broker/declaration validation and candidate receipt hashing. Authority is now
rechecked immediately before terminating the prior owner and immediately before
installing the compared candidate. A15th native test revokes precisely at these
late checks: pre-stop refusal retains the original PID, and post-stop refusal
keeps the prior selection installed with launch count1 and no restoration or
replacement. Evidence: /tmp/sl-2395-integrated-native4.log, all15 passed.

## Actual post-effect Broker loss and reopen

The generated real Broker controller now passes both durable managed_stopped
and managed_finalizing seams. The trusted fixture observer pauses only after
the actual phase commit. The host stops its real pinned Broker, proves exit and
then releases the native owner. After stop, the update commits failed while
keeping the prior selection and launch count1; it does not install or restart.
After a completed replacement, terminal success commits while the peer is
offline, with distinct old/new owners and launch count2. Owned shutdown settles.
The host restores the actual peer, then a second native reader reopens, verifies
the unchanged terminal ledger and confirms zero repeated effects.

The fixture imports the unchanged production Operations::load and actual
Scheduled reader/coverage before recovery and retains both leases. Its catalog
projection stub always panics and is never used; it cannot substitute success
for a source projection. An optional trusted onStopped fixture callback runs
after normal gateway shutdown, only when supplied by the controller. Default
setup journeys are unchanged. Initial attempts requiring an empty operator
ledger and an earlier hook that disturbed the baseline autostart proof failed
and remain retained; the passing final hook preserves the complete baseline.

Evidence: /tmp/sl-2395-integrated-real-broker5.log; strict all-target API Clippy
/tmp/sl-2395-integrated-broker-clippy2.log. The first new-example lint run
failed field-reassign-with-default; the fixture now initializes the same closed
Options directly, without lint suppression. The fixture uses locally cached
verified selections and makes no release acquisition or publication claim.
The driver is staged under rust/api/tests/fixtures/managed_broker.rs until
qualified shared wiring moves it into an API example. The focused setup-hook
patch is retained with the fixture. Independent review, actual hosted backends
and normal protected delivery remain outstanding.

A long qualified TMPDIR exposed a fixture-only environment mismatch: the gateway
and credential producer used that temp directory while the separate native
driver omitted it. Native credential validation correctly selected a different
expected socket name and refused state before effects. Preserve TMPDIR=tmpdir()
in both driver and reopen environments, matching the source producer; no native
validation or socket fallback changes. The counterexample is retained in
/tmp/sl-2395-broker-long-red.log. Both exact corrected controller runs pass:
/tmp/sl-2395-broker-long-final.log with the long verification temp prefix, and
/tmp/sl-2395-broker-short-final.log with TMPDIR=/tmp.
