# #2769 proposed command-bound continuation protocol · review required

This document is a proposed architecture, not approval or an implemented profile.
It is bounded to SPEC-2769 RL1–RL4 and has no enrolled signed-update authority.
No product change may proceed until a different reviewer and the coordinator
accept the complete state, channel and native lifetime design below, including
whether the proposed explicit user control is appropriate.

## Entry and authority

Propose a new explicit `serve` option resolved within `runtime_launch.rs` rather
than a new top-level dispatcher; reconcile the exact spelling with #2770 before
implementation. Its retained launcher remains the foreground owner. It alone
creates a dedicated private process-containment owner and the gateway, and owns an
anonymous, narrowly inherited duplex control channel. The channel is a capability:
only explicitly whitelisted endpoint handles are inherited, the child proves its
expected parent/channel and component image before command-custody admission,
and EOF or parent loss revokes the channel. A PID or a caller-supplied channel
name is never sufficient. The launcher reads an explicit, bounded user request to
resume from its already-held input channel after a loss; EOF or anything other
than the exact request refuses. It performs at most one continuation per request,
never polls or starts unattended recovery. The proposed input interface is an
open review decision; noninteractive callers and terminal behavior need a safe,
explicit contract before implementation.

The control channel carries freshly generated owner material and a typed versioned
message; material is not placed in environment variables, command-line arguments,
logs or receipts. Use a new command-bound profile and domain, never broaden the
existing `LASSO_SUPERVISED_HTTP` v1 mode. Before opening runtime, require the
normal held command-custody admission plus the verified channel, exact generation
and owner commitment. Bind the prior locator and its workspace/catalog physical
identities to that admitted command claim; retain the existing native worker guard
and lease as independent fences. Existing v1 and ordinary launcher behavior must
remain unchanged. Details of key derivation and frame layout are deliberately
unselected until the channel and authority model have an independent review.

## Containment and state transitions

`NEW -> LIVE(g) -> LOST(g) -> VERIFIED_EXIT(g) -> ADMITTED(g+1) -> LIVE(g+1)`
is the only successful recovery path. There is no transition from `NEW` or an
unverified/lost channel to `ADMITTED`. The original root's held process object,
verified image and the retained containment object remain live in the owner until
exit is positively observed. On Windows propose suspended gateway creation and
assignment to an unnamed held Job before execution; wait for the original process
handle and Job accounting to report all descendants exited. On Linux propose an
isolated product child acting as dedicated subreaper, with no unrelated children,
original-child identity and completion only after all adopted children are
reaped and `ECHILD` is observed. This proposal must establish that every service
and custodian descendant is actually contained despite nested process behavior;
if native containment, service-tree exit or handle identity cannot be established,
refuse without execution. A signal, sleep, PID lookup, service count, guard lock
or unrelated process exit alone is not this proof.

Before successor creation, revalidate the exact command record, locator,
workspace/catalog and held component identities, prior generation, private
channel and settled journal, then acquire the actual exclusive lease and matching
guard. The successor rechecks these under its own opened handles, atomically
publishes a pending generation, receives worker guard acknowledgement, and only
then arms it for effects. A committed generation consumes the predecessor once;
failed or indeterminate rotation preserves its markers and data and refuses
recovery. No cleanup is authorized by a merely missing locator or observed exit.
Existing owner-custody cleanup and v1 guards cannot be bypassed to make the new
profile work; any required handoff API must be designed and independently
reviewed before use.

## Source and proof boundaries

Prospective owned sources are new launcher containment/channel modules,
`rust/launcher/src/runtime_launch.rs`, a separately versioned gateway profile in
`rust/api/src/bin/lasso-gateway.rs`, and narrowly scoped state/custody primitives
under `rust/state/src/` only where current APIs cannot express the binding.
Coordinate top-level `rust/launcher/src/main.rs` with #2770; this proposal does
not own that file. Existing historical tests remain intact. Before source code,
review the exact existing `CommandCustody` transfer/Drop behavior and reconcile
it with any proposed retained claim; a naive second `create` will refuse the
still-present original lock. Review worker and service process containment as a
whole, including how parent/channel revocation interacts with a live gateway.

Required evidence is real installed launcher and verified images, native Windows
x64/ARM64 and Linux, exact original held owner and full tree exit, single explicit
resume, wrong/foreign/stale and duplicate authority, changed files/markers,
pending/crash-at-every-transition, parent and channel loss, revocation, live
service descendant refusal, unsupported containment, preserved ordinary failure,
retained data, guarded operation exact no-replay, prior-reader behavior, actual
CLI and keyboard TUI reconnect and clean shutdown. Source review, compile checks,
mock peers and test-harness-only custody cannot qualify these claims. The separate
#2771 enrollment/trial protocol is not designed or authorized here.

## Review findings requiring resolution before implementation

The first review found that RL2's lease handoff cannot be implemented by the
parent retaining the exclusive workspace lease while expecting the successor to
acquire it. The design must specify a no-gap admission fence and ordering:
prior gateway and all descendants exit and release their lease/guard; the retained
supervisor holds and verifies an independent exact command-custody fence; only
its authenticated successor can acquire the actual lease/guard and recheck the
prior binding; ordinary and legacy competing entrants must remain excluded for
the entire interval. Current `Runtime::open_profile` requires command custody
when the command lock is present, but that observation alone does not prove all
other readers, old writers and recovery tools honor the proposed fence. Audit and
prove every affected entry before selecting this mechanism. Design the exact
sentinel transition and original/successor `CommandCustody::Drop` responsibilities;
never remove the original record merely to permit a new `create`.

Revocation must be linearized with every effect admission, not merely enqueue a
shutdown signal. A proposed gate atomically closes when the verified private
channel reports EOF or revocation; after that observed transition no new effect
may enter, and already admitted effects must either complete under their valid
lease or leave durable unknown state which refuses replay. Identify every effect
entry and prove the gate cannot be bypassed; if this cannot be done, no positive
continuation is authorized. Observing EOF is distinct from the physical instant
the other process died, and no claim of instantaneous remote detection is made.

Containment is also unselected. Windows must demonstrate that Job assignment,
limits, inherited handles, nested Jobs and breakaway behavior actually retain the
entire supported tree. Linux must demonstrate containment across adopted/orphaned
children and all supported spawn/namespace behavior; a subreaper alone is not a
general confinement guarantee. Unsupported or unverifiable trees refuse rather
than assuming `ECHILD` proves absence outside the containment domain. The exact
stdin/user request frame, behavior on partial input and noninteractive streams,
lease/custody ownership for each crash boundary, and generation commit/revocation
order remain open decisions. A new full independent review must cover their actual
resolved design before product work.

## Coordinator-selected parent claim candidate

The coordinator selects for review a retained v2 parent claim rather than a
per-generation command-lock transfer. The continuously living product supervisor
creates and holds the exact legacy-visible command record once, identifying
itself as owner; the named file, identity, nonce and bytes remain unchanged
across the two gateway generations. A child receives a distinct authenticated,
non-owning admission over the private channel, with no capability or `Drop`
right to remove or replace that claim. The prior locator and retained parent
claim fence legacy and ordinary startup while the authenticated successor
acquires its own actual exclusive workspace lease and guard and rechecks both
physical bindings before publication or effects. There is no delete/recreate,
PID-only custody or assumption that a missing locator grants authority.

The actual legacy `withCrossProcessFileLock` reader uses the JSON `pid` to test
whether the recorded owner is alive before stale-lock recovery. That is a
compatibility observation for this continuously live parent, not sufficient
proof of native parent/channel custody or full exit; native identity remains held
and independently verified. Review the transient recovery sentinel, owner-death,
PID-reuse and process-visibility/permission cases and prove every direct native
and legacy entry path remains fenced or fails closed. Preserve the existing
non-retained command claim and its Drop behavior. Define the v2 claim and
non-owning child types so only the parent can retire its exact claim after clean
shutdown and all descendants have exited.

A source-only review identified an essential qualification: public native
`Workspace::open`, `open_existing` and `open_bound` use `open_mode` and can
perform recovery under the native lease without `Runtime::open_profile`'s
command-lock scan. Broker inventory rejects the command-lock sibling before its
own recovery, but that does not fence these direct state APIs. Enumerate every
entry and establish a supported non-mutating fence under the same held physical
claim before considering the parent-claim design ready. Existing Linux service
custodians are per-tree subreapers and do not prove launcher-wide containment.

The selected interaction is an explicit opt-in retained serve with one bounded,
affirmative resume frame on its private control input only after VERIFIED_EXIT.
EOF, partial, duplicate, malformed, unexpected-state or ambiguous input refuses;
no automatic restart loop exists. Complete frame syntax, OS channel inheritance,
peer verification, descendant containment, effect revocation and crash/lease
state transitions remain review gates, not implemented claims. If the selected
parent claim cannot fence any real entrant, retain the counterexample and stop
this design rather than weakening the old lock or the recovery requirements.

### Candidate direct-state fence, still subject to whole-path review

A possible resolution to the direct-state counterexample is a separate private
v2 retained marker under the held `.service-lasso` directory. The parent first
obtains the actual exclusive native workspace lease, proves no prior active
owner, creates and verifies the marker and parent claim under held physical
identities, then releases that lease only after both fences are durable. Every
public state acquisition path must inspect this marker before namespace creation
or recovery and recheck it after acquiring the actual lease. In its presence,
only a separately typed, authenticated non-owning v2 admission bound to the
held parent/channel and exact marker may proceed; absent, mismatched, changed,
partial or unreadable markers refuse. This must include `open`, `open_existing`,
`open_bound`, `open_runtime`, `inspect_committed`, Broker and every other route
that can mutate or recover state. Existing v1 paths retain their behavior when
the v2 marker is absent. The marker is not authority by itself, and no ordinary
API may remove or repair it.

After prior tree exit, the parent keeps the exact claim and marker fixed; the
successor acquires the real lease, rechecks both held/named identities, then
acquires the matching worker guard and performs the separately reviewed generation
transition. If an old direct opener raced marker creation while holding the lease,
the parent cannot create/commit its marker until that opener exits. If the opener
raced after the marker was committed, its post-acquisition check must refuse before
recovery. Verify these properties at each actual mutation boundary, including
namespace creation, and prove every legacy/direct caller is covered before
adopting the candidate. OS-level same-user tampering, partial marker creation,
claim loss and recovery sentinel interactions must fail closed; no unreviewed
marker parsing or optimistic absence check is acceptable. This paragraph is a
proposal for review, not a completed universal-entry audit or authorization to
change state APIs.

Independent source review identified a compatibility counterexample to the
marker-only fence: already-released binaries using direct `Workspace` acquisition
cannot be retrofitted to inspect a v2 marker. Once the old gateway releases the
native lease, such an opener may acquire it and recover or mutate without the
new check. The retained command lock has not been shown to fence every such
entry. Therefore the marker-only candidate does not prove universal exclusion;
require an independently enforced storage/OS or reader-version compatibility
fence with actual pinned historical direct-writer controls, or refuse this
coexistence and continuation. Do not claim that updating current state APIs
solves historical binaries. This counterexample blocks product implementation.

Do not assume file-handle inheritance solves the cross-platform lease gap.
[Microsoft LockFileEx documentation](https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-lockfileex)
states that inheriting a locked file handle does not itself grant the child access
to the locked region. Linux `flock` has different open-file-description semantics.
Any handle-transfer design requires actual native proof and cannot be inferred
from the other platform.

A possible but materially broader design is to keep the native state lease and
runtime in a continuously living product-owned state actor, and expose only a
private authenticated operation channel to a replaceable gateway frontend. An
old direct writer would remain excluded by the actual unchanged native lease;
the successor would not reacquire it. This is not a small handle handoff: the
state/runtime ownership boundary and every operation, guard, service lifecycle,
revocation, parent loss and uncertain-effect transition would need redesign and
full independent review. It is recorded as an alternative for assessment only;
no source scope, semantics, feasibility or authorization is inferred.

### Minimum-reader and continuously held lease assessment

The existing minimum-reader fence may exclude historical native state readers
once a fully committed incompatible generation is present. It does not yet
establish this profile: Core `0b8449f58` already accepts minimum reader 2,
so any new incompatibility would require a distinct later reader contract and
actual pinned-reader tests, not reuse of 2. In that pinned source,
`recovered_head` validates published snapshots and journal before its recovery
writes, but when no journal exists it may remove an uncommitted `candidate.json`
without decoding it. A crash during initial fence publication therefore needs a
separate first-publication/nonmutation proof; a fully committed fence cannot be
assumed before its commit point. Unknown or unsupported readers and all legacy
entry paths remain explicit until tested.

A supervisor-owned lease may exclude unchanged old readers continuously, but
existing gateway `Runtime` owns its `Workspace` and performs state/recovery
operations itself. A child cannot simply open another exclusive lease while the
parent retains it; nor does inherited Windows file-lock access establish a
solution. A real parent-mediated workspace admission would need a single held
state/runtime owner or a rigorously specified privileged operation channel,
complete fencing of direct mutations, parent-loss revocation and preservation of
all existing guard and journal semantics. Compare this larger design against a
fully committed new minimum-reader fence and the actual effect/containment model
before selecting either. Neither alternative has been proved or authorized.

Generated native Linux experiment using the actual `state-fixture inspect`
compiled from pinned Core `0b8449f58bdf9dee7f0f33dd418b26f32de15083`
(reader SHA-256 `8dc4dde1ca4bad2754150f45a173e3e50c9fb27412431b53717e288e2a5f5fd6`)
confirmed the candidate boundary. The ordinary committed head and accepted
snapshot remained v1 in all staging cases. A committed v3 head, a published
journal whose `after.minimumReaderVersion` was 3, and a published v3 head each
refused without changing the five generated state files. An ordinary head with
only a private pre-journal v3 candidate, including the Linux staged-journal
bytes form, was accepted and the old reader removed `candidate.json`. The
`minimumReaderVersion` field in the published journal therefore fences that
specific reader before recovery writes, but no pre-journal fence or universal
old-reader guarantee is established. The initial incorrectly permissioned
fixture was discarded; the retained run used mode 0600, a real ordinary-open
control and removed its generated roots. Windows and other historical binaries
remain untested; production format and code were not changed.

## Fresh-workspace-only floor candidate · under evaluation

The coordinator asks to evaluate, without changing existing user workspaces, an
explicit opt-in that exclusively creates a fresh private workspace and installs a
new incompatible minimum-reader floor before creating any supervisor authority,
private continuation material, command binding, gateway, service or effect. The
ordinary committed generation stays unchanged until publication; the parent holds
the actual exclusive lease throughout staging and proves the new head and accepted
snapshot fully committed, synchronized and free of pending journal/candidate before
admitting retained ownership. A crash before that admission is only unadmitted
fresh initialization: `candidate.json` contains no prior retained owner material
or trusted retained evidence. It is not interpreted as a prior retained session.
The pinned Linux experiment supports only the five state-file observations stated
above: journal-published v3 and committed v3 refuse that old reader unchanged;
a pre-journal candidate may be removed. No broader old-reader or Windows claim is
made without native proof.

This ordering may avoid asking the old reader to preserve nonexistent retained
evidence before the floor commits; it does not solve the separate full descendant
containment, effect revocation, command/channel binding or direct-entry audit.
After the floor is committed, verify actual pinned historical readers and all
supported prior product entry points refuse before recovery, creation or effects.
If a reader ignores the floor, if a partly initialized path can contain retained
material, or if the fully settled commit cannot be established, refuse the opt-in.
The product format and existing workspaces remain unchanged until a complete
protocol, backward-compatibility boundary and independent review are approved.

The current `validate_reader_transition` rejects lowering the minimum-reader
requirement, and an old binary that refuses v3 cannot itself perform an in-place
downgrade. A clean explicit rollback is therefore not established by this proposal.
Evaluate separately whether a settled, stopped owner can export a representable
snapshot to a newly created private prior-compatible workspace while holding the
original unchanged, verify the exact prior reader and all relevant data, and
perform an explicit user-selected cutover. In-place floor removal, journal repair,
implicit data migration or automatic rollback is not authorized by this candidate.
If compatibility or a safe user-controlled downgrade cannot be proved, keep the
feature unqualified rather than changing the minimum-reader guard.

Compatibility detail: the current reader validates a present minimum-reader
field against the single `FENCED_READER_VERSION` value 2. Merely replacing that
constant with 3 would reject existing v2 workspaces. Any reviewed evolution must
continue to admit the existing v1-absent and v2 formats while separately admitting
v3 and preserving monotonic reader transitions; exercise real existing v1/v2
and prior readers. This is a requirement for design review, not approval to change
that validator.
The new floor must never be raised for ordinary or existing workspaces. The
separate generated-only reader-fence proof and reviewed rollback design precede
any v3 adoption. Reconcile later develop changes including #2768 (`dec205874`)
before any production scope selection.

A second generated Linux experiment used the actual prior `state-fixture`
compiled from pre-v2 Core `697d6a4f30e8e8ffcf8ae0cae28eba42a54bcf0c`
(reader SHA-256 `3fa9c98a65cc0a156f9ac3621fe7315827d11b2719170ea096708551c0fc24c0`).
It reproduced the same results for the same five sampled state-file names and
ordinary-open control. These are deliberately constructed phase shapes, not an
actual process-kill test, and do not qualify Windows, every prior binary,
complete workspace security metadata, rollback or production v3.

#2770 proposes a separate fresh-cache binding marker under `native-state`.
For any future combined opt-in, the #2769 incompatible reader floor must first
be fully settled before that cache marker or any retained binding is created.
Each feature validates its own marker and physical identity; neither grants
authority to the other. Include both markers in prior-reader, crash, retention,
export and rollback proof. Current source inspection found no general state-entry
allowlist, but this is not proof of compatibility or an approved shared design.

### Rollback assessment boundary

A separately reviewed export/cutover would need to keep the v3 source owner
stopped and physically fenced for the whole operation, read only a proven fully
settled snapshot without invoking implicit recovery, enumerate every document and
external binding, and prove representability in the target reader's actual schema.
The target must be a new, exclusive, private workspace, never the original; a
real pinned prior reader must open it and verify all required semantic data and
replay/operation state before an explicit user-selected cutover. Workspace and
catalog physical identities, client cache links and service ownership cannot be
silently copied or treated as equivalent across that cutover. Any unsupported
document, active/pending operation, surviving service, ambiguous lease or failed
verification leaves the original untouched and the target unselected. Determine
safe target disposal separately without deleting unknown data.

This is a review scope only. Existing `Workspace::snapshot` goes through
`recovered_head`, which can perform cleanup, and `inspect_committed` acquires
its own exclusive lease. Neither by itself is an already-proved read-only export
under another actor's held lease. An API, a complete format/identity mapping,
actual prior-reader controls and crash-phase tests are still required. No rollback
support is claimed.

The same generated Linux five-name phase-shape control was also run using the
real prior reader from `556058342d112866a3d0154f00b8bfd3f6a742e5` (the #2770
prior source; reader SHA-256
`38df922581c1d27750148ba025d9ffa9f4f4c2df6407a459b70683a1782e6d80`).
It reproduced the same ordinary, committed, journal-published and pre-journal
results. It did not exercise the #2770 marker, Windows, process-kill timing,
full namespace metadata or rollback, and is not qualification.

### Windows helper-control failure diagnosis

The first generated-only ARM64 custody-control run reported failure without a
per-control result; preserve that receipt and the original x64 job. A separate
ARM64 diagnostic may repeat only the same five helper controls on fresh generated
fixtures and emit fixed control names with pass, fail, error, skipped, or
unavailable statuses. It must not emit private logs or paths, execute prior
readers, relax a control, or replace the original evidence. This diagnostic is
not a reader compatibility or product authority result.

### Hosted Linux namespace preflight diagnosis

The six hosted generated-reader jobs failed with no study result or retained
fixture, and their generic failure receipt did not identify a stage. A separate
hosted preflight may report fixed namespace setup stages and closed exception
classes or numeric errno on native Linux x64 and ARM64. It must not invoke a
reader, alter runner configuration, relax isolation, or replace those failures.
The failed Windows helper controls may likewise be diagnosed in a separate
run using only fixed test names, closed failure/error classes, and numeric OS
error codes. Do not emit exception text, paths, state content, or invoke readers;
retain both original host failures and the first ARM64 diagnostic.
Native ARM64 preflight run 53068111571 failed writing the namespace setgroups
mapping with permission denied (errno 13); it did not open a reader or study
fixture. This shows a runner restriction in that preflight, not the specific
cause of the prior generic reader failures. Do not change runner settings or
weaken namespace isolation to obtain a result.
The x64 job in that same preflight run independently reported the same
setgroups mapping denial (errno 13). Neither host preflight ran a reader.
ARM64 helper errors remain unlocalized ValueError results, and the original
security-writer and reparse negatives did not first prove a successful baseline
snapshot. Their prior passes therefore do not establish the intended refusals.
A separately reviewed helper-only diagnostic may report only a closed mapping of
fixed fixture failure stages and add successful baseline checks before negatives.
Unknown errors remain unavailable; no reader execution or relaxed check follows.

The subsequent ARM64 positive-baseline diagnostic failed with four named-identity
and one chain-changed errors; no reader ran. Python 3.13 may represent Windows
file IDs and volume serials using `FileIdInfo`, while the helper compared them
with legacy `BY_HANDLE_FILE_INFORMATION` fields. This is a portability hypothesis,
not an established host cause. Reconcile comparisons using the same native
held-handle identity representation on both sides, retain separate Python
before/after identity comparisons, no-follow and sharing checks, and all
original negative controls. Add ordinary baseline and changed-name controls.
A distinct review and fresh helper-only native observations are required before
any prior-reader trial; unavailable native identity still fails closed.
Keep directory and child-file security descriptor observations separate so
each unchanged check compares the same held object. The helper-only diagnostic
retains its five named controls and adds a representation-mismatch baseline
within the first control.
The b5a0287b ARM64 helper-only run retained three directory-changed errors,
one held-root FileNotFoundError and one reparse pass. Split the existing
unchanged directory identity and security checks into fixed closed diagnostic
stages, and prevent context cleanup from masking the held-root rename outcome.
Keep the same five controls, physical checks and no-reader boundary. No native
cause or compatibility follows without a separately reviewed rerun.
The c05085c5 ARM64 diagnostic reported three directory-identity errors, a
rename-allowed failure and one reparse pass, without a reader. A source audit
found the directory identity row was overwritten by a child-file row before
the directory recheck; keep those values separate and add a generated mixed
file/directory baseline. Preserve the unexpected rename as an unresolved
custody failure, not evidence of a safe held root. Any further Windows run is
helper-only, separately reviewed, and cannot enable a reader.
For the held-root control, the current held directory opens request metadata
only; Windows attribute-only opens do not establish the ordinary share-denial
behavior being tested. In generated private fixtures, request the existing
FILE_LIST_DIRECTORY read right on those held directories, matching the snapshot
traversal, while retaining no-delete sharing, named/held checks and the unchanged
rename-refusal control. This is a source-supported explanation, not a native
success or proof against preexisting handles. Preserve the original rename
failure and all pending runs; any new helper-only run requires distinct review.
The 684e5c6a ARM64 helper-only run passed four of five controls, including
held-root rename refusal, but did not refuse an already-open WRITE_DAC-only
handle; no reader ran. Ordinary share masks do not establish exclusion of
security-descriptor changes through such a handle. Preserve this result and
retain the security-writer control as a failure; neither before/after descriptor
comparison nor the generated-root premise proves preexisting writer exclusion.
A custody design or separately scoped observation needs review before any
Windows prior-reader trial. The x64 job remains a separate pending result.

### Separate stock Linux 22.04 comparison

A distinct generated-only comparison may use stock hosted Ubuntu 22.04 x64
and ARM64 where the exact pinned study and prior-reader source can satisfy the
same compiler, interpreter, private user/mount/PID namespace, immutable image,
fixture custody and phase controls. Use a separately reviewed issue-scoped
workflow, preserve its own results and all original 24.04 failures, and do not
change runner policy or infer 24.04, Windows, installed or rollback support.
Unavailable prerequisites or any failed phase remain failures. The earlier
independent stock-host namespace prerequisite is only a reason to measure this
separate host; it does not establish these reader results.

Stock 22.04 run 53110904441 at 3afc7aad completed all six native x64/ARM64
and pinned-reader combinations. Each generated ordinary and pre-journal shape
opened with the expected comparison; each of five journal-published or committed
shapes was refused with unchanged snapshot. All 54 comparisons matched, where
the pre-journal expectation includes candidate removal. This observes generated
shapes only, not killed-writer timing, 24.04, Windows, rollback or qualification.
The original 24.04 namespace denials and Windows writer-control failure stand.

### Generated Windows custody proposal

Review a separate generated-only Windows observation under a fresh isolated
runner with no unrelated fixture writers. Exclusively create the private parent
and phase roots, retain their original identity, initialize with the current
private-workspace fixture, and prove the old-reader phase shapes remain exact.
Bind each pinned reader image and contain its entire tree in a Windows Job
before resume; require verified tree exhaustion and complete held identity,
content and security comparisons. Unknown custody, exits or phase shape refuse.
The existing preopened WRITE_DAC negative remains a failure and cannot be
reclassified: descriptor comparisons do not exclude transient security writes.
This premise does not claim protection from arbitrary prior or same-account
writers. Concrete implementation, controls and native hosts require separate
review before execution; no existing-state, product, rollback or release claim.

For the separate generated Job mechanics control, a failed Job termination,
active-zero query or held-exit verification is `cleanup-unverified`, never a
clean exit or custody success. Stop immediately without another case or any
reader, emit a closed nonzero failure receipt, bound generated child lifetimes,
and retain the failure. The fresh ephemeral hosted runner is the final disposal
boundary for this failed control; runner teardown is not evidence of descendant
exit. Exact controller, timeout, runner lifecycle and workflow require distinct
review before native execution.

Before a generated Windows reader can run, hold its source-built executable
as an ordinary single-link non-reparse file without write or delete sharing,
validate bounded PE host type and exact build-record digest, and bind the
suspended process to that still-held image before resume. Revalidate held and
named identity and bytes after the whole Job has exited. A generated image-only
control may separately test mismatch, foreign-host, mutation/refusal and held
identity without invoking any historical reader. Unavailable image custody or
preexisting writers remain refusal; this prerequisite alone grants no reader
or product authority and requires exact review before any native control.

Generated-only ARM64 controls on 74c34679 and 9de6a67a observed the owned
supervisor-death process tree exit and a held, generated interpreter image
with its fixed negative controls; the latter retained its fixture until runner
teardown. Both reported closed verified process exits. The x64 jobs remain
separate pending observations. These controls invoked no historical reader and
do not resolve the failed arbitrary preopened security-writer negative or prove
fixture initialization, old-reader phases, product compatibility or rollback.

Before comparing Windows reader phases, an independently reviewed generated
initialization control must compare fresh private workspaces created by the
current fixture and each exact pinned prior fixture. Source-build provenance,
native image/Job custody and same-runner prerequisites must be established
before any fixture process starts. Hold the generated parent, revalidate each
new root, wait for each complete Job to exit, and compare normalized names,
types, content and security observations without equating distinct roots'
physical identifiers. Missing, changed or ambiguous content refuses; no
existing workspace may be selected. Retain generated fixtures on failure and
stop before further cases on unverified cleanup. This isolated create-only
comparison is not proof of old-reader recovery, Windows writer exclusion,
rollback or product compatibility. Exact implementation, native failure
controls and workflow require review before execution.
Here `readerInspection: false` means no separate `inspect` action on a prepared
phase. A historical fixture's `create` itself invokes its workspace-open path
on its newly created empty root; this observation does execute that path.

The source-bound fixture workflow must use separate newly created Cargo target
and build directories for the pinned current and prior sources, clean exact
checkouts and locked dependencies. Build processes must be bound before resume
and contained through verified whole-Job exit before either fixture runs; any
unknown build or cleanup stops the case. The generic comparator's source labels
are unverified; only the reviewed workflow's clean checkout, fixed commands and
before/after image digests can support an external-build-workflow attribution.
Its receipt may not imply a provenance guarantee for independent invocations.
Refuse Cargo configuration files or redirected `.cargo` directories along
the source checkout's ancestor chain before and after each build; use a fresh
generated Cargo home and never load an existing user configuration. These are
source-isolation checks, not authorization to alter any existing configuration.

The retained ARM64 create-only run 53122472894 stopped at the current build
with an unavailable result and unverified process-tree exit after its generated
Job and image prerequisites passed. A separate, reviewed current-source-only
build diagnostic may identify its first unavailable stage using fixed labels for
configuration, image acquisition, spawn, process wait, Job-empty observation,
and settlement. Record entered/completed stages and a closed cleanup status;
missing, malformed or interrupted observations remain unavailable. Preserve the
original result, run no fixture or prior reader, and change no build, custody,
isolation or host-policy gate. Failure or uncertain cleanup stops the diagnostic;
ephemeral runner teardown is not evidence of process exit. Exact instrumentation,
controls and native workflow require independent review before execution.

The independently reviewed ARM64 attribution at 23fcaba3 observed the generated
current build reach its process wait and complete the helper's settlement and
image-close path; the closed receipt did not distinguish a nonzero exit from a
wait exception or establish its cause. Preserve that observation and all earlier
failures. A separately reviewed current-source-only diagnostic may distinguish
zero, nonzero, timeout and other wait outcomes and report only fixed prerequisite
and bounded compiler-output categories. It must preserve the exact locked build,
source isolation, held-image binding, Job and same-runner gates; no raw output,
paths or arbitrary error text are emitted. Missing, ambiguous or interrupted
observations remain unavailable, and uncertain cleanup is never called verified.
No fixture executable or prior reader may run. Exact instrumentation, negative
controls and native workflow require distinct review before execution.

The reviewed ARM64 current-build text diagnostic at 8aaf3c9b reported only the
fixed compile-summary and linker text flags. This is an observation, not a cause.
A separate reviewed current-only diagnostic may split fixed linker text into
known missing-tool, invocation, missing-input/library, architecture and selected
LNK-code observations, and inspect native toolchain prerequisites as closed
presence/host categories. It must preserve all prior bounded capture, clean
source, configuration, native host, held-image, Job and cleanup checks. No
compiler output, paths, arbitrary error codes or environment values may leave
the runner. Unrecognized, missing, malformed or uncertain evidence remains
unavailable; no prior reader or fixture executable runs. Exact classifier,
prerequisite controls and workflow require independent review before execution.

The reviewed ARM64 linker split at a1d8361b observed a linker invocation
failure, with the selected LNK-code flags absent and the runner/build LIB,
VC-tools and Windows-SDK environment indicators unset. A separate controlled
current-source build may initialize the stock runner's native ARM64 MSVC
host/target environment inside the generated process only. It must independently
bind and verify the selected compiler and linker images and target SDK library
directories, retain exact source, native-host, private Cargo home/config,
Job, image, exit and cleanup gates, and expose only closed prerequisite/build
receipts. PATH name lookup alone is not image identity or proof that a compiler
was invoked. Unknown toolchain discovery, image/SDK binding or cleanup refuses;
no system configuration, host policy, user workspace, fixture execution or prior
reader may be changed or invoked. Exact initialization, bounded controls and
workflow require distinct review before native execution.
The generated environment may instead be constructed directly from uniquely
selected, held stock VC and SDK inputs without running VsDevCmd, provided native
ARM64 compiler/linker images and target library/include directories are bound
and the allowed PATH/INCLUDE/LIB values are derived solely from those held
inputs and held system/Rust directories. This is a constructed environment, not
an observation of VsDevCmd or proof Cargo invoked a selected tool. Unknown
selection, alias, dependency, custody or cleanup remains unavailable; the same
exact source, host and process gates apply. Concrete derivation, controls and
workflow require independent review before native execution.
The reviewed constructed ARM64 MSVC run at 59353515 passed its source/host,
portable and same-runner Job/image controls but returned selected inputs and
build stage unavailable. The failure location is not established. A separate
reviewed current-only control may add fixed, nonthrowing stage observations
for discovery, held roots, version selection, directory/image/archive custody,
pre-build recheck, Cargo wait and post-build/close. Preserve the exact constructed
environment, tool/source/SDK/process and cleanup gates; a missing or failed
marker cannot prevent cleanup or establish it. No paths, arbitrary exceptions,
raw tool output, fixture execution, previous reader or host-policy change is
permitted. Exact instrumentation, negative controls and workflow require distinct
review before another native execution.

The separate ARM64 stage run at 71624e78 reported a failure inside Visual
Studio root discovery; cleanup remained unverified. Its hosted image identifies
Visual Studio Enterprise 2026 under the major-version `18` directory and lists
ARM64 C++ tools and Windows SDK components. The fixed-root study may include
that documented stock installation alongside its existing 2022 candidates,
while still requiring exactly one ordinary non-reparse root, held identity,
native ARM64 tools, SDK inputs, and every existing build and cleanup gate.
Multiple installations, missing inputs, or uncertain custody remain unavailable.
The image inventory is a prerequisite observation, not proof of selected or
invoked tools. Exact candidate and native workflow require separate review;
no prior reader or fixture execution is authorized by this correction.

The separately reviewed ARM64 run at 759a8dd5 held and rechecked selected
constructed inputs, observed a zero Cargo wait result, and then reported the
coarse `job-empty` stage with cleanup unverified. That stage also covers later
image/configuration/output checks, so it does not establish active membership,
deadline exhaustion or successful cleanup. A separately reviewed current-only
diagnostic may record closed, nonthrowing substage and deadline-at-entry
observations around the existing operations, without adding a wait, extending
the single deadline, inspecting or naming arbitrary processes, or changing
cleanup. Preserve the original result; missing, malformed or uncertain evidence
remains unavailable. No prior reader or generated workspace trial follows.

The reviewed ARM64 diagnostic at 273a9d96 observed a positive deadline at
entry to the existing Job-empty wait, followed by raised Job wait and capture
settlement calls; cleanup remains unverified. A separately reviewed current-only
follow-up may record fixed categories from the existing active-count, held-exit,
deadline and cleanup calls, without issuing extra process queries, changing
call ordering, extending the shared deadline, naming members, or treating forced
cleanup as success. Missing observations remain unavailable and prior receipts
remain separate. No prior reader, workspace fixture or product claim follows.

The independently reviewed ARM64 run at ec0e44a4 observed a nonzero last Job
active count and an expired deadline after the wait; the held-exit call was not
observed, capture settlement raised, and overall cleanup remained unverified
even though the existing cleanup call returned. This does not identify a Job
member or establish final disposal. A separately reviewed current-only
follow-up may query only the diagnostic controller's own membership in the
new generated Job before spawn and observe the existing cleanup operations'
closed outcomes. It must not enumerate, open or identify unknown processes,
add another wait, extend the deadline, or count forced cleanup as success.
Previous observations remain separate; no prior reader or workspace fixture is
permitted by this diagnostic.

The ARM64 run at 8cb51f97 observed the diagnostic controller outside its
owned Job, a nonzero active count after Cargo returned zero, and returned forced
abort/close calls; the overall result and cleanup remained unverified. A
separately reviewed generated-only follow-up may query only that unnamed owned
Job's bounded member list immediately after its existing wait fails and before
cleanup. Report fixed count and executable-basename classes only when each
member is held, live and checked against the same Job and image twice; missing,
changed or inaccessible observations remain partial/unavailable. No raw PIDs,
paths or process output, arbitrary process discovery, new waits, deadline
extension, process termination or inferred natural exit is permitted. Preserve
all prior receipts and cleanup behavior; forced cleanup cannot become success.
No prior reader, workspace fixture or product claim follows.
The member lifetime checks may use zero-time handle observations only; they add
no blocking wait and do not authorize termination or claim a stable process
identity after the held handle is released.

The post-deadline member-sampling draft was not run: synchronous member queries
could delay the existing owned-Job cleanup and have no proven execution bound.
For a separate generated-only comparison, a reviewed ARM64 workflow may run
one unchanged constructed-environment control and one otherwise identical build
with Rust's documented `-C linker-flavor=lld-link` option. Use fresh separate
hosted runners and output/build/home roots, the same source and native toolchain
checks, 600-second build deadline and owned-Job/capture/cleanup gates in both.
Report closed per-case outcomes; do not infer a process identity, actual linker
invocation, causal fix, native reader compatibility or qualification. Different
hosted machines and failed or unverified cleanup remain explicit limitations.
The comparison must not alter or retry the original receipt or run a reader.
The paired cases may be compared as matching selected tool inputs only when
closed per-case digests of the held compiler, linker, Rust compiler and three
selected VC/SDK archive sentinels match, in addition to exact source and native
host. These digests identify selected held inputs, not actual invocation or the
entire toolchain; unmatched, missing or unverified inputs make the comparison
unavailable. The two independent runner environments may still differ.

The reviewed comparison at 3e3ecfae observed Cargo exit zero followed by an
unverified Job drain in its default case, while its separately hosted lld-link
case returned a nonzero Cargo exit with only a generic compile-summary text
match. Selected held-input digests matched; these results do not establish
actual linker invocation, complete environment equivalence or a causal fix.
A separate current-source-only diagnostic may classify fixed rustc option,
target/backend and linker-discovery text in the bounded complete stderr of the
lld-link case. The classifier must reject malformed, partial, overflowed or
unavailable capture, expose only fixed match categories and retain unknown as
unknown; matching text is not a cause or an invocation witness. Preserve the
same native host, clean source, held tool inputs, Job, deadline and cleanup
gates, all prior receipts, and the prohibition on running a fixture or prior
reader. Exact patterns, negative controls and workflow require distinct review
before native execution.

The separately reviewed lld-setting run at 75dd9426 observed a fixed
linker-not-found text match with Cargo nonzero and complete bounded capture;
the closed result identifies no executable or cause. A distinct generated
current-only ARM64 build may select a fresh held byte-identical native copy of
the Rust toolchain's rust-lld as `lld-link.exe` through the target-specific
Cargo linker setting. The Rust source image, exclusive generated copy and
ancestor identities must be independently held, bounded, native-image checked
and rechecked through the build and cleanup; unavailable custody or identity
refuses. This setting is a requested selected input, not evidence of actual
invocation. Preserve all previous results, exact source, host/toolchain, Job,
exit, timeout and cleanup gates; no prior reader or generated workspace fixture
runs. Exact copy/dependency custody, controls and workflow require separate
review before native execution.

The independently reviewed generated current-only ARM64 build at 3f628499
completed with the held requested Rust-linker copy, Cargo exit zero, Job empty
and held-root exit within the existing deadline, and observed capture and
helper cleanup. The result does not prove which linker was invoked. A separate
reviewed ARM64 create-only comparison may build current and each pinned prior
state fixture with the same held-copy selection and all existing source,
toolchain, image, Job, exit, deadline and cleanup gates, using distinct fresh
build, target and linker-copy roots. Recheck each source and image digest before
and after the generated fixture comparison and bind the closed receipt to the
actual source and image hashes. No earlier reader executes and no recovery,
rollback, installed or product qualification follows. Any missing identity,
failed build, ambiguous cleanup or incomplete receipt refuses. Exact controller,
source/image binding, negative controls and native workflow require distinct
review before execution; the old failures remain separate.

The separate 02e3a72e ARM create-only run completed both held-linker builds in
all three source cases with observed helper cleanup, but current fixture image
admission returned unavailable and no fixture comparison ran. Preserve those
failed results. A separate reviewed current-only generated diagnostic may
report fixed entry/completion stages for the existing bounded output read,
native image hold, verification and close. It must retain the exact build,
source, host, held tool, Job, deadline and cleanup checks, emit no image bytes,
paths or raw errors, and treat failed or ambiguous observation as unavailable.
It may not run the generated fixture or a prior reader. Exact instrumentation,
negative controls and workflow require independent review before execution.

The separate 461843ad current-only ARM image diagnostic observed a successful
bounded read followed by a held-image constructor failure; its cause remains
unknown. A separately reviewed current-only diagnostic may report fixed
constructor stage outcomes for the existing held-chain, named metadata,
native open, physical identity, named identity and native-image validation
operations. The original constructor, cleanup, size, host, no-follow and
sharing checks must remain unchanged; missing or ambiguous stages are
unavailable, no raw paths or error values are emitted, and no fixture or prior
reader executes. Exact delegation, negative controls and workflow need distinct
review before execution. Preserve all previous failures and receipts.

The separate 7435937d ARM constructor diagnostic observed the existing
held-chain and target native-open calls return, then the physical-identity method
raise before named identity or PE validation. A returned native-open call is
not proof of a valid handle. A separately reviewed current-only diagnostic may
project fixed success/failure and bounded field categories from the identity
query already performed by that method; it must not make additional native
queries, emit numeric values, change validation or cleanup, or infer a cause.
Unknown and partial observations remain unavailable. Preserve every prior
failure, and require exact controls and workflow review before execution; no
fixture or prior reader may run.

The separate 7c09fe54 ARM identity diagnostic observed the existing image
identity query succeed with ordinary attributes, nonzero identity and bounded
size, but link count other than one; the strict image gate refused. Preserve
that result. Under the exclusive generated hosted-runner premise only, a
separately reviewed create-only path may hold the exact freshly built output in
its held generated tree while permitting a positive multi-link count for this
source alone. The source handle must deny new write/delete sharing, retain and
recheck physical/named identity and bounded full native bytes before and after
an exclusive copy; uncertain sharing, identity or close refuses. Bind the
exclusive writer's identity to a distinct fresh destination and require the
unchanged strict single-link HeldImage and native PE/digest checks there. The
copy may then be used only in the generated create comparison under all prior
source, Job, exit and cleanup gates. This does not establish safety of arbitrary
multi-link files, exclude preexisting writers, run a prior reader or qualify
recovery. Exact source and destination custody, controls and workflow require
independent review before native execution.

The 301d7370 held-copy create attempt returned unavailable in all three ARM
cases before fixture comparison. Static inspection identified that its inherited
named-identity check still required one link, so it could not admit the observed
multi-link source. A source-only positive-link named check may correct that
inconsistency while preserving no-follow file open, named/held physical identity,
nonzero index, PE/digest checks and close-failure refusal. The strict one-link
reader and destination checks remain unchanged; no arbitrary multi-link or
preexisting-writer safety follows. Exact code, negative controls and distinct
workflow review remain required before another generated trial.

The separately reviewed 490f7455 ARM create-only run matched generated current
and prior fixture creation for all three pinned sources, with strict held
single-link image copies and observed process-tree exit; it did not run a
separate reader inspection. A distinct reviewed ARM generated-phase study may
now use fresh current-created roots and each exact source-built prior fixture
copy to inspect the existing nine ordinary, pre-journal and published-floor
shapes. Bind each prior image before process resume and hold/recheck image and
ancestor identities through verified full Job exit. Hold the generated parent
and each root; take complete bounded no-follow identity/content/security
snapshots before and after, and require the expected exact opening, candidate
removal or published-floor refusal without unrelated changes. Distinguish an
expected closed reader refusal from process, capture or custody failure; a
nonzero exit alone is insufficient. Any timeout, forced abort, unknown tree
exit, identity or snapshot difference stops the study and remains unverified.
Use the same source, image, Job, deadline and cleanup gates in the same fresh
runner; no preexisting workspace is selected. This generated observation does
not resolve the preopened security-writer failure or establish rollback,
installed compatibility, arbitrary-writer safety or product qualification.
Exact phase controller, reader response categories, negative controls and
native workflow require independent review before execution.

The separate ff0e9dac ARM reader-phase study retained its unavailable results;
a generic failure does not identify the failed phase, reader response, cause or
cleanup. A separately reviewed generated diagnostic may wrap the unchanged
phase runner and report only the first fixed failing phase/stage, with no raw
paths, output or errors. Delegation must preserve the existing reader image,
Job, response, snapshot, timeout and cleanup behavior; an observer failure must
not interfere with cleanup or turn unavailable into success. Failed or missing
cleanup remains unverified. Use the same fresh generated source/host/image
bindings and only a separately selected pinned prior source; no product,
rollback or arbitrary-writer claim follows. Exact wrappers, failure controls and
native workflow require independent review before execution.

The separate dac39c20 ARM diagnostic reached the ordinary phase response
check after the reader process and bounded capture returned, but that check
refused and overall cleanup remains unverified. A separately reviewed single-
source generated diagnostic may categorize only the existing response's exit
class and fixed stdout/stderr match classes, without exposing output or adding
process calls. Preserve the original response admission, timeout, image, Job,
snapshot and cleanup behavior; unexpected, partial or invalid results remain
unavailable and no causal claim follows. Exact wrappers, negative controls and
workflow require separate review before execution; earlier failures stand.

The separate 1183e76b ARM ordinary-phase response diagnostic observed exit
one and the fixed owner-error category; it did not identify a failed object or
establish an ACL cause, and overall cleanup remains unverified. Before changing
fixture construction, a separately reviewed generated control may compare the
same pinned prior reader's bounded inspect response on two fresh, unseeded roots:
one created by the current fixture and one by the prior fixture. Require strict
held source-bound images, suspended owned-Job binding, complete observed tree
exit and exact before/after held identity/content/security snapshots for both.
Only fixed opened/owner categories may be emitted; any other response, mutation,
unknown exit or cleanup failure refuses. No existing workspace is selected.
This control cannot establish which object caused an earlier owner error,
prior-reader recovery, arbitrary-writer safety or product qualification. Exact
controller, negative controls and workflow require independent review first.

The separate cf57d232 ARM unseeded control observed the pinned prior reader
open both current-created and prior-created fresh roots with matched snapshots.
It does not identify the object behind the earlier seeded ordinary owner error.
A separately reviewed same-root generated control may inspect a fresh current-
created root, add only the two exact existing seed files, and inspect it again
with the same held prior image and unchanged Job/exit/cleanup checks. Compare
held snapshots around each inspection and verify the seed delta consists only
of the intended bounded file bytes and the containing directory's permitted
write-time change. Emit fixed opened/owner categories only; uncertainty,
unexpected seed mutation or cleanup failure refuses. Preserve the separate
prior-created unseeded result, all earlier failures and no arbitrary-writer,
causal-object, recovery or product claim. Exact control and workflow require
independent review before execution.

The separate 3b0734bb same-root ARM control observed the pinned prior reader
open the unseeded root and return the fixed owner category after exactly the two
ordinary seed files were added, with matched reader snapshots. This associates
the changed response with that seed step but does not identify an object or
prove an ACL cause. A separate reviewed generated-only control may exclusively
create the same fixed seed bytes with an explicit owner/DACL descriptor copied
from the held, named native-state parent. Hold and recheck the parent identity
and descriptor before/after, bind each exclusive writer to its held/named
single-link file and exact bytes/security, and retain all source/image/Job,
response, snapshot and cleanup gates. Unknown descriptor, substitution, write or
close refuses; no existing data or host policy is changed. Actual reader
acceptance is an observation, not assumed. Later phase mutation, arbitrary
writers, recovery and product qualification remain separate obligations. Exact
native API, negative controls and workflow require independent review first.

The separately reviewed ecd40a59 ARM explicit-security seed control observed
the pinned prior reader open the same current-created root before and after the
exact two-file seed, with matched seed delta and reader snapshots. This does not
identify an ACL cause or establish recovery. A distinct reviewed generated-phase
trial may construct each existing phase's fixed files once using the held-parent
explicit-security backend, provided every phase's names and bytes—including the
partial journal and published/accepted generations—match the original seed and
shape functions exactly. Permit only the four fixed state filenames; retain
exclusive creation, held/named identities, security/byte rechecks, strict
reader image, Job, response, snapshot and cleanup gates. No existing workspace,
arbitrary writer, rollback or product qualification follows. Exact parity,
negative controls, native APIs and workflow require separate review first.

The separately reviewed 8a76ce47 generated ARM phase study observed all three
pinned prior sources open the four ordinary/pre-journal shapes and refuse the
five published-floor shapes with matched snapshots. This remains generated
host evidence, not arbitrary-writer, rollback, installed or product authority.
A distinct reviewed x64 create-only study may build current and pinned prior
fixtures on a fresh native x64 runner under the existing owned-Job, image,
deadline and source/config gates. Within the same child and only after verified
build and settlement, hold the exact generated output and create a distinct
strict single-link native copy; the refactored copy operation alone must not
assert build exit or source provenance. Keep source/build/target/home/copy roots
fresh and separate, bind exact source and image hashes in the reviewed workflow,
run no separate prior-reader inspection and refuse every uncertain cleanup.
Exact build/copy integration, negative controls and native workflow require
independent review before execution. Preserve all earlier results and failures.
