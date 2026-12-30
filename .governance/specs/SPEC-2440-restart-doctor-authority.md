# Restart-bound Doctor authority (#2440)

Active Development design under #2416, #2415, #2300, #2425 and #2379.
This specification defines a bounded first slice approved by the coordinator on
2026-12-31. Standalone Doctor success grants no restart authority. Historical
checkpoints below describe earlier candidates, not proof of this integration.
All effects require a current authority fence, and interrupted outcomes retain
durable receipts. Current dependency and exact-candidate proofs remain required.

## RD1 · Explicit original restart grant

Initially admit only an explicitly confirmed HTTP Admin service restart for one
target with no dependencies or dependents. An initial stopped target is eligible
only when installed/configured and its actual absence is verified. That grant
binds priorOwner=None and confers no prior stop or restore rights. A live target
must bind the actual original owner lifetime. Keep runtime-wide
restart, autostart, MCP roles, updates, schedules and arbitrary hooks outside this
slice. Their current launch refusals remain. Reuse the original service restart
plan and bind its Doctor preflight effects before confirmation; preserve the
canonical public restart_runtime effect and bind individual Doctor programs in
the private original grant, as the unchanged reference does. Do not invent
a second implicit grant after standalone execution. Preserve unchanged public
field grammar or report an explicit unsupported client contract.

Bind actual actor, credential/browser session, workspace, service, complete
ordered effect set, generation, worker epoch, declaration identity, source/native
program and arguments/environment commitments, original owner lifetime and exact
restart-plan identity. Inputs cannot supply a PID, executable, command or grant.
No force option bypasses Doctor, Broker, custody, health or authority checks.

## RD2 · Preflight before relinquishing the prior owner

Compare actual reference lifecycle/actions.ts and recovery/doctor.ts behavior.
Run the bound Doctor preflight before stopping the original process. Preserve
block/warn/continue and timeout results and truthful history/counts. A blocked,
uncertain, stale, revoked or cancelled preflight cannot stop or restart the target.
Keep the original process and desired intent intact when custody is still proved.

Reserve space for all terminal/unknown records before admitting intent and retain
one private restart ledger linked to the exact Doctor claim and original plan.
Persist intent before each effect. Recheck current Broker authority, program,
manifest, actor/session, generation/epoch and original owner before Doctor launch,
prior-owner stop and replacement launch. Existing owned descendants may settle
and commit observations after authority loss; settlement confers no fresh effect.

## RD3 · Bounded launch admission

Keep the existing ordinary launch gate. Any internal Doctor-aware start path must
consume exact successful/warn-allowed committed evidence linked to the same
original restart grant, not a caller flag, generic status or another operation.
Do not erase Doctor from the inventory or mutate its manifest to pass validation.
Retain all other unsupported-policy and executable/receipt/health checks.

Require confirmed original-owner exit before replacement launch. Replacement
failure must prove its custody settled before any restoration. Restore prior
running intent only if the original grant explicitly covered restoration and
current authority still permits it. Otherwise preserve a stopped/uncertain result
and require a new explicit operator decision. Never relaunch an ambiguous owner.

## RD4 · Recovery, replay and compatibility

Validate linked Doctor/restart/command/workflow journals under their leases before
recovery, desired startup, autostart or readiness. Reject missing, contradictory,
stale and unsupported linkage. Interrupted effects keep unresolved custody and
cannot become retryable because a reader ignored the new document. Preserve
existing standalone Doctor records and actor-scoped replay without a new effect.
A standalone claim cannot be promoted into restart evidence.

Default public Doctor cancellation semantics remain unchanged. A public restart
cancellation contract requires its own explicit consuming-client proof; internal
authority loss must still drain the owned child. No implicit cancel negotiation.

## RD5 · Proof and delivery gates

Use generated private catalogs and real native custodians. Compare unchanged
reference restart/Doctor histories for success, block, warn, continue and timeout.
Prove original owner stays live during preflight, no replacement after refusal,
actual old/new identities on success, confirmed teardown before restoration and
no unrelated process effects. Wrong role/session, logout during policy/effects,
changed program/receipt/declaration, stale plan, dependencies and force must refuse.

Kill/reopen at each durable Doctor/stop/launch/terminal boundary. Preserve exact
ledger bytes, unresolved custody, no replay effects and old-reader write/reopen.
Exercise actual Broker loss before every new effect and after an owned child has
started. Include current #2474 effect fences and #2475 session fences in disposable
composition. Run actual typed-client requests only after their contract is signed;
keep UI and installed qualification claims separate.

Dependencies are not yet landed as a complete integrated candidate. Develop the
single-target implementation in disposable composition until reviewed dependencies
can integrate normally. Keep #2395 managed updates separate. Full #2248 HTTP,
backend/host qualification, installed distribution, release and user data adoption
remain outside this bounded result.

## Actual stopped-reference eligibility checkpoint

The coordinator approved the stopped-target amendment conditionally on actual
unchanged reference behavior. A generated reference HTTP run with an explicit
local Admin token installs/configures a stopped native service with an enabled
Doctor, consumes its actual service_restart availability/preview/confirmation,
runs the Doctor once, starts the service and returns a succeeded operation. The
owned service is explicitly stopped before listener shutdown. Evidence:
/tmp/sl-2440-reference3.log. Initial fixture runs omitted required description
and failed at install; those negative setup logs remain retained.

The reference public plan retains effects:[restart_runtime] and canonical
confirm service-restart phrase. Source server/index.ts binds Doctor executable
revisions into the private original restart grant and rechecks them before
execution. This observation grants no native ordinary start bypass. Actual
current CLI/TUI preview acceptance and all native execution/recovery proofs
remain outstanding. No runtime code is implemented at this checkpoint.

## Native initial-state admission and reader-fence design

An actual current native listener refuses config for the enabled Doctor manifest
with409; install409 alone is not evidence of Doctor rejection because native
plain-executable services have no artifact to install. The native status contract
already treats a plain executable declaration as installed. Evidence:
/tmp/sl-2440-native-eligibility2.log. The first fixture attempt used nonprivate
workspace permissions and failed before readiness; that setup failure is retained.

For the bounded initial transition, admit explicitly authorized configuration of
a stopped plain-native target only after the existing Doctor declaration/program
binding validates read-only. Materialization executes no Doctor step. Preserve
every other configuration restriction and all ordinary launch/autostart refusals.
Do not mutate or strip the inventory manifest. Artifact installation remains under
its existing separate authority and is not broadened by this first eligibility
proof. The same original service_restart grant then controls Doctor and launch.

Use a private bounded restart ledger with explicit linkage to its separately
namespaced Doctor child claim. Persist original restart intent before child
admission, stop intent and launch intent before those effects. A new optional
closed lifecycle schema marker records adoption of this restart journal. Older
readers that do not understand the marker must refuse before writing or launching;
they cannot ignore a prepared parent before a child Doctor record exists and
resume old desired intent. This deliberately fences completed as well as
interrupted new-schema workspaces from those readers; rollback requires a proved
compatible snapshot. No automatic downgrade or marker removal is admitted.

Validate marker/ledger/linkage under the retained reader leases before recovery.
Interrupted parent or child records become uncertain, suppress desired startup
and keep the workspace fail-closed. A committed standalone Doctor result is not
restart evidence. Native implementation and proof for this design remain pending.


## Native staged implementation checkpoint

The owned disposable composition uses signed integrated base67268f13, the new
restart_doctor.rs module and the focused shared wiring patch retained under
rust/core/tests/fixtures/restart-doctor-wiring.patch. The integration test is
staged as fixtures/restart_doctor.rs until those dependencies are integrated;
it is copied to tests/restart_doctor.rs only in that disposable composition.
No public HTTP restart adapter is supplied or advertised by this checkpoint.

Four native tests pass: explicit configuration executes zero Doctor steps while
ordinary start remains refused; initial stopped and subsequent live restarts
use committed linked claims and distinct process owners; block/warn/continue/
timeout outcomes are truthful; invalid configuration and revoked original
authority execute no process. Evidence: /tmp/sl-2440-native-sixth.log. Strict
Core all-target Clippy passes on the final native checkpoint
(/tmp/sl-2440-core-clippy3.log). Autostart declarations remain
outside this bounded restart admission, rather than granting implicit startup.

An explicit immutable previous-reader test passes separately with binary SHA256
42c8787b9e38f30387295ef1a924020de151d7a4fb24db3fbc86ec98406da3dc.
Both prepared/no-child and completed new-schema states are refused before
readiness and byte-preserved by that reader. Prepared state is generated by a
controlled observer panic after the real durable parent commit, not by a killed
process; physical crash-boundary proof remains outstanding. Current recovery
quarantines unresolved custody and refuses readiness; repeated refusal performs
no new write. Completed current-reader reopen accepts a new explicit restart
grant and does not infer ordinary startup rights. Evidence:
/tmp/sl-2440-reader-fence.log. API/session/real Broker-loss and final integrated
client execution proofs remain outstanding; this is not delivery completion.


## Native expiry and physical termination proof

The original claim expires_at is authority expiry, not a retention timestamp.
Recheck it during polling, after preflight hashing and immediately before stop,
after stop before launch, and both checks in verify_restart_launch around the
last current-input/Broker verification. Expiry requests the owned Doctor cancel
path and grants no restoration. A callback returning true cannot extend it.

Five native tests now pass, including crossing expiry at durable stop intent
and durable launch intent while authorize() always returns true. The former
preserves the exact original process; the latter leaves the target stopped.
Both retain exactly one main-program invocation and two Doctor invocations.
The first two test attempts used an incorrect path for the materialized main
counter and failed at the assertion read; those logs remain retained. The fixed
assertion counts actual generated invocation files under the materialized run
root. Evidence: /tmp/sl-2440-native-expiry3.log.

The separate physical SIGKILL test passes at prepared/no-child, child admission,
stopped and launch intent. Each terminates the real native owner test process
after the named actual durable commit. The unchanged reader refuses without
writing; current recovery marks uncertainty, refuses readiness, and repeated
reopen performs no further write or Doctor/main effect. This test supplements
the earlier panic seam rather than describing it as a kill. Evidence:
/tmp/sl-2440-physical-kill3.log. Final all-target strict Core Clippy passes:
/tmp/sl-2440-core-clippy5.log. Live-owner physical crash, public HTTP adapter,
actual Broker-loss and integrated client execution remain outstanding.


## Staged public restart adapter checkpoint

New restart_doctor policy and restart_doctor_operations owner modules are
retained unexported on the issue branch, with the API/gateway wiring against
67268f13 in fixtures/restart-doctor-api-wiring.patch. The owned composition
compiles all API targets and passes strict all-target API Clippy. It retains
private original bodies in the native owner, sends only closed request shape
and native commitment to the policy worker, binds browser/direct actors and
checks the current session after worker policy before admission and throughout
asynchronous preflight. Public cancellation remains unavailable; owner loss
uses private cancellation and cannot grant restoration or launch.

The generated HTTP controller passes initial stopped restart, subsequent live
replacement, exact confirmation, malformed input/Observer denial, actor-bound
read/replay and restart reopen. An actual blocked generated Doctor child is
cancelled after browser logout; the original service stays live. Peer browser
and direct-token operation reads are404 and peer confirmations are409. Native
ordinary start remains refused. The controller reports three Doctor invocations,
not two, because the separately observed revoked attempt actually starts.
Evidence: /tmp/sl-2440-http-client5.log.

The same run invokes the unchanged pinned Rust TUI Client's Restart preview
and unchanged pinned CLI preview with empty PATH and before/after binary hashes.
Rust source01723902247e449561c7e488fa9243c240c1b5b1, qualification example
binary7c16c779419da5f3deca59f3ee138d9065ceeaa1eeea6f16a7dbdcaaad00971c;
CLI sourced0837fbeb16937f30cf5c91d7b7fbc34755a592a, binary
2620fc4511609ce3fc27776f0fb3b0262b74c5fb8ae18e7c03fe2d4f90fdede0.
These are preview-only invocations, not client execute or UI adoption. CLI uses
an explicit generated local-admin connection profile with tokenEnv; its ordinary
--core-url plus local-admin environment does not forward that header for these
operator routes and correctly received401. Initial fixture invocations also
omitted HOME and read the wrong service DTO field; those red logs remain.
The current controller does not claim in-run reference comparison or real
Broker-loss proof. Both remain required before final scope qualification.


## Reference, real Broker and scope-regression checkpoint

Native dispatch claims only enabled-Doctor service_restart previews, plus its
own explicit restart-doctor plan/confirmation/operation namespaces. The canonical
service-restart phrase is shared with ordinary restart and cannot select this
adapter by itself. A self-review found the earlier broad claim captured a plain
service; a first correction still captured its generic confirmation phrase.
Those red outcomes remain retained. Actual plain configure/start/public restart
now succeeds through the original generic owner, with a distinct process and
launch count2. Enabled-Doctor availability is separately captured from the actual
native restart getter; before configuration it is unavailable with no expected
revision. Namespaced service IDs are decoded consistently. These are scoped
changes; ordinary Doctor launch authority remains refused.

The updated HTTP proof also runs an independently rooted unchanged TypeScript
reference. Both stopped and live restart plans and completed operations match
after removing opaque identities, source revisions and timestamps. The reference
runs its actual Doctor and main programs, each counted independently. Its copied
existing compiled build is frozen in the owned composition; this does not claim
a fresh source rebuild. Build witness is recorded at
_verification/rust-ga-2379/2440/reference-build-snapshot.json. Native and
reference leaf/Doctor counters were initially shared in one reference filename;
that assertion failure is retained, and the generated program now writes
separate explicit Doctor and main counters. Evidence:
/tmp/sl-2440-plain-reference2.log (also actual pinned CLI/TUI preview).

Actual pinned Broker HTTP proof passes offline admission with no effect or
write, loss during a real first Doctor step, refusal of its second step, failed
parent/child receipts and preservation of the original live owner. Replay is
unchanged after peer restart. The initial assertion expected private failed
instead of the correct blocked-preflight phase; that red log remains retained.
Evidence: /tmp/sl-2440-broker-third.log.

A separate native driver pauses only after actual durable stop intent or launch
intent. Real peer termination then refuses the next effect: the former preserves
the prior process, the latter stays stopped, both commit failed receipts and
never launch a replacement. Restored-peer reopen preserves terminal bytes and
launch counts. It retains the production Operations/Scheduled readers and their
coverage during open. Evidence: /tmp/sl-2440-broker-boundaries1.log. To build the
staged driver after applying native/API wiring, copy tests/fixtures/restart_broker.rs
to examples/restart-broker.rs before cargo build --example restart-broker.

The physical kill proof now covers six seams for both initially stopped and
previously live targets: parent prepared, child prepared before parent
acknowledgement, child admission, actual running Doctor child, stopped and launch
intent. Custody locks must settle before cleanup; current recovery quarantines
only the interrupted claim and preserves the prior terminal receipt. An early
live-case assertion incorrectly required the already completed original receipt
to become unknown; that failure remains retained. Final12-scenario proof:
/tmp/sl-2440-physical-live4.log. Core22 library and API11 library tests pass.
Final integrated CI/receipt registration and protected delivery remain pending.

## SR1–SR6 · Approved monotonic native-store reader fence

Coordinator reserves the scoped rust/state change to2440 after actual published
crash proof found accepted.json and journal.json changed before Saved refusal.
SR1: preserve exact default v1 bytes before explicit adoption; a closed monotonic
minimum-reader header grants no lifecycle authority or implicit live switch.
SR2: first durable restart parent commits this fence with its private epoch and
linked ledger; retain all actor, input, custody and child guards.
SR3: reject unknown/downgrade reader requests and decreasing journal transitions
before writes; ordinary later commits preserve the adopted minimum.
SR4: exact previous binary first passes a framed, zero-effect pre-adoption control,
then refuses head or journal.after before readiness or recovery-file mutations.
SR5: distinguish an uncommitted pre-journal candidate from adoption and exercise
all cross-schema persistence phases and unrelated commits. No implicit replay.
SR6: after standalone proof compose #2425 offline reader6c379621, and the range
intersection against e976fb32, with exact previous binaries and distinct review.
Keep2440 blocked until the stronger published-store recovery case passes.

Earlier negative-only2440 reader calls omitted supervise and tested a ready string
instead of its actual framed handshake. Those older causal marker claims are
withdrawn; retain the logs. Corrected2 schema/12 physical controls pass on3acec457,
but do not cover generic-store Published recovery. That actual remaining red is
/tmp/sl-2440-published-reader-red.log; only changed fixed filenames are emitted.
Standalone2416 uses supervise correctly and is unaffected. Fresh pinned source
client/Broker gate passes /tmp/sl-2440-current-full3.json, without resolving SR3-6.
No host, client execute, UI, default-profile, live migration or GA claim is added.


SR1-SR3 implementation checkpoint: Snapshot minimumReaderVersion is omitted for
v1 and explicitly2 only on the restart parent's fenced commit. All ordinary
commits preserve it; invalid, unknown and downgrade API/header/journal inputs
are rejected. Current runtime requires both this minimum and its private epoch/
ledger link. The field is compatibility admission only, not action authority.
State4 tests pass on the standalone branch and3ace composition, including exact
v1 serialization and five publication-phase recoveries; a first setup failed
because an empty freshly-created store had no state.json yet and is retained.
Actual old-reader Published refusal now preserves all recovery-file bytes:
/tmp/sl-2440-published-reader-green1.log. Corrected12 physical cases with positive
pre-adoption controls also pass: /tmp/sl-2440-minimum-physical1.log.
SR4 all prior-reader journal phases and SR6 offline/range compositions remain
pending; keep the integration gate blocked and do not infer their results.


SR4-SR5 standalone actual-reader checkpoint passes all five storage seams:
CandidateSynced is uncommitted v1, so the prior reader may discard it and open
with zero effects; no reader-fence adoption is claimed there. JournalSynced's
future header in journal.after refuses the prior reader before any recovery-file
write, while a compatible reader discards the unpublished transaction at v1.
Published/Accepted/Cleaned refuse the prior reader without changing any of the
five recovery files; compatible recovery preserves minimum2 and quarantines the
parent before readiness. An unrelated compatible commit preserves the minimum
and unresolved custody; repeated old/current reads cannot replay an effect.
Evidence: /tmp/sl-2440-minimum-publications1.log. CI admission requires all five
closed witnesses with exact types, including the intentionally allowed
uncommitted Candidate case; four negative admission-control tests pass.
The min-reader implementation preserves default serialization, rejects null/
unknown values and decreasing journal transitions. Standalone State4 tests and
corrected physical12 tests pass; joint offline/range qualification remains SR6.


### SR6 ranged endpoint composition

The #2507 composition must preserve its bounded reservation/reprojection and
healthchecks. A restart commitment distinguishes unchanged declared endpoint
intent from the original owner's verified selected configuration. Any retained
selected-port observation is private, ordered, bounded and validated against the
current declarations; it grants neither a new range nor a new target. Rechecking
a live fallback after its explicit stop must not silently compare it with the
preferred port. An initially stopped target whose materialized selection cannot
be verified remains refused. Fresh launch selection still occurs only through
the existing reservation policy and late Doctor authority fences. Actual proof
must hold the preferred port, observe fallback, exercise stopped and live Doctor
restart, verify rendered/health and Network allocation projection, and show that
Fleet exposes no invented address. This section is an obligation, not a passing
result; the isolated composition remains unqualified until observed.


SR6 isolated integration checkpoint: e976fb32 plus the retained command-v2
offline inspector and #2451 a79cca8f correction passes the full strict helper
(/tmp/sl-2440-range-full1.json). Four freshly built pins include CLI/TUI preview,
55605834 native reader and e976fb32 offline gateway. Six native tests, schema2,
physical12, publication5, range3 and offline2 controls pass; HTTP/reference and
both actual Broker-loss phases pass. The public cancellation flag remains false;
client execute and UI adoption are not claimed. API strict Clippy passes.

Private originalPorts now commits the ordered selected original configuration
with prior owner identity. Restart inputs bind declared intent separately;
original render is verified before stop and after stop, selected launch render
is verified again immediately before launch. Only existing bounded reservation
selects new addresses. Actual held-preferred fallback, live fallback restart and
preferred-now-free transitions pass health, selected Network allocation, source
immutability and no invented Fleet address. Deliberate render edits after
admission retain the original PID and bytes without replacement. Endpoint-
dependent existing render mismatch remains failed, preserves original bytes and
launches nothing; #2515 owns any future guarded reconciliation. No rewrite was
added. This checkpoint does not replace distinct review, #2513 joint proof,
required hosted gates or protected delivery. Wiring fixtures now target exact
e976fb32 instead of the superseded 67268f13/3ace activation bases.

The same full gate now also binds all seven candidate binaries before/after
effects and pinned consumers (/tmp/sl-2440-range-full2.json, PASS). The exact
e976fb32 TypeScript source was separately built into an owned dist using pinned
Node22.23.2, without writing shared dependency/build links. Fresh-source HTTP
reference and Broker reruns remain separately recorded; frozen earlier reference
builds are not relabeled as this new build.


### SR7: #2513 native control composition

Preserve both command-custody admission checks, continuation recheck, linked
reader admission and original gateway paths before recovery. Confirmed native
shutdown must drain the same restart Doctor owner used by other shutdown paths;
it may cancel/settle owned work but grants no replacement launch. The stopped
checkpoint predicate must validate the private restart ledger and refuse any
unfinished or unknown parent, even if ordinary phase/owners say stopped. Prove
prepared/no-child and completed custody separately, byte-preserving inspection,
active Doctor shutdown cancellation with no replacement, exact receipt reopen
and prior-reader fences. Existing normal locator, shutdown authorization and
continuation cases must remain intact. These are integration obligations, not
an execution authority or a generated-file reconciliation grant.

SR7 local red/green: /tmp/sl-2440-a05-quiescent-red.log proved a stopped
checkpoint could report true with a real prepared/no-child parent; the corrected
predicate validates the linked private ledger and returns false for unfinished
or unknown custody, while completed custody remains true with byte-preserving
inspection (/tmp/sl-2440-a05-quiescent-green.log). Existing active-operation
mutation fencing already refuses native shutdown with doctor_busy; preserve it.
The explicit cleanup call is consistency with other exits, not authority to
bypass that fence. The HTTP proof observes active shutdown 409, normal EOF
cancellation settlement, then confirmed idle native shutdown 202 and cancelled
receipt reopen/replay without a new launch (/tmp/sl-2440-a05-shutdown-green2.log).
An initial positive body incorrectly used the descriptive instance projection
instead of nativeBinding and was refused; the corrected proof uses the actual
public native binding. Earlier red logs remain retained. Full latest-tree,
canonical launcher and protected-host qualification remain pending.


### SR8: verified prepared checkout integration

Preserve #2517's verify-only prepared launch, all Broker/accounting fences and
no materialization. A prepared call cannot carry typed Doctor launch admission
or proceed while any restart parent is active, prepared or uncertain, including
when verified no-command baseline entries leave the selected list empty.
Prove a valid empty-plan positive control, real prepared/no-child and active
parents refusing without byte/effect changes, cancellation followed by resumed
empty verification, and the existing real prepared checkout crash/recovery
suite. Preserve #2519's pre-recovery current() and all monotonic reader checks;
repeat actual prior-reader and storage seams after the signed merge.

SR8 targeted proof: the first fixture intentionally failed Doctor admission on
unrelated disabled definitions and was not counted. With all twelve verified
no-command entries, the pre-parent empty-plan control succeeds; the unguarded
prepared entry then returned success during a real active parent (red retained
in /tmp/sl-2440-2d-prepared-red2.log). A direct restart-busy admission fence now
refuses both active and prepared/no-child parents without changing state bytes
or launching a service. After explicit owned cancellation, empty verification
succeeds again (/tmp/sl-2440-2d-prepared-green.log). All four original prepared
checkout tests, including physical kill and absent-configuration refusal, pass
(/tmp/sl-2440-2d-prepared-suite.log). The common launch preserves its prepared
verify-only branch and rejects combined prepared/Doctor admission; Doctor's
private launch explicitly selects the non-prepared path. Prior reader and full
latest-merge proof remain required before accepting this integrated candidate.


### SR9: cold controller input ordering

On exact2788f147, process/API inputs and both required examples are built by
native(), but lasso-native is first built after restart_inputs.execute in all
scope and never before it in contracts scope. Isolated reproduction with a
fresh target confirms ValueError before pinning because native is absent, even
though both examples exist (/tmp/sl-2440-2788-cold-red.json).

The shared Linux restart entry must build State and Process binaries, Core
binaries and API binaries/examples before candidate_identity. Keep the strict
before/after identity check; do not repin after effects or mask stale inputs.
Use the same entry for contracts and all. Preserve the separate earlier #2527
state_fixture preparation and the later full Core examples needed elsewhere.
Prove real cold missing-input denial, then preparation replacing an actual stale
Core binary and full unattended restart execution with stable candidate bytes.
No candidate build or source write is allowed in a parent's shared target.

## Current develop integration boundary (2026-12-31)

The staged Broker consumer #2338 and prepared checkout #2517 remain open. This
slice preserves the current refusal of Broker-declared service policies before
reading executable or environment inputs and before persisting or executing any
Doctor or restart effect. It does not substitute plain environment for a Broker
consumer. Prove that denial and unchanged bytes/effects, and separately exercise
the landed #2300 actual Broker credential and effect fences for otherwise eligible
plain generated services. Prepared checkout remains governed by its existing
fail-closed admission; no new checkout authority is inferred. Earlier composition
checkpoints above are historical and do not establish either dependency on this
candidate. All issue acceptance remains required; unsupported dependent scopes
remain explicitly separate and open.

### Offline inspector boundary

The current `operator-workflow-v1` offline inspector cannot validate the new
restart/Doctor linkage. Until a separately qualified inspector can validate all
linked journals, it must refuse any workspace containing a restart journal before
reporting inspection success. Preserve ordinary pre-existing workspace inspection,
read-only behavior, and previous-reader refusal. Prove prepared and completed
restart workspaces are fenced with exact unchanged bytes and no selection authority.
