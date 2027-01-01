# Development · #2804 · Preserve native roots during first operator acquisition

## P1 · Selection and preservation
Before a new legacy operator cache is created, the launcher must establish whether the selected workspace is already a dedicated native lane, including a cleanly stopped lane. If so, refuse new legacy-cache creation without changing the workspace or existing service data. Do not delete, move, recover, adopt or reinterpret any existing object. Preserve valid existing historical offline caches, separately selected client roots, and explicit #2770 fresh bindings and their precedence. Informational commands retain their current non-creating behavior. This does not implement default same-root coexistence or repair an existing collision.

## P2 · Concurrent initialization
A native initialization and a first legacy-cache creation targeting the same absent or empty root must not both publish incompatible state. Any admission mechanism must establish exclusion or a race-free winning claim before mutation; a pathname existence check alone cannot prove that. If the client wins, native initialization may refuse without modifying the cache; if native custody wins, the client must refuse without creating the cache. Uncertain identity, overlap or concurrent ownership must fail closed without deletion or adoption. Do not relax the native workspace root check or introduce a new authority for existing state.

## P3 · Proof and sequencing
Require distinct architecture review before implementation. Exercise the actual CLI and TUI dispatcher against generated runtime-first and stopped native roots, absent and empty separate roots, historical valid offline caches and explicit fresh bindings where available; verify unsuccessful acquisition, exact retained state and clean native restart. Add controlled concurrent-initialization proof, negative and data-identity regressions. Sequence launcher integration with #2772; require applicable native hosts, normal protected review/checks and postmerge verification. No live roots, release, deployment or migration.

## P4 · Shared fresh-root arbitration prerequisite

The native owner, including direct gateway entry, and the legacy client must
participate in the same fresh-root claim or an independently proven equivalent
atomic single-winner primitive. A client-only lock or marker observation does
not serialize a native writer. Bind arbitration to the physical root identity;
for absent roots account for exclusive creation and for existing empty roots
prove the same identity through admission and release. An interrupted claimant
must leave no marker that a later owner silently adopts; any uncertain retained
state refuses without deletion or recovery. Do not introduce persistent extra
root entries. Prove native-first and client-first winners, a paused contender
and crash/interruption on each claimed native host. Any change outside launcher
selection requires explicit scope reconciliation before implementation. A
concrete protocol and its exact implementation require distinct architecture
review before code or trial.

## P5 · Proposed ephemeral directory-handle claim (review pending)

Candidate protocol: open the selected physical workspace directory without
following redirects and acquire an exclusive OS-backed lock on that directory's
held handle. No pathname lock, persistent marker or lock file is added. All
fresh native admission paths, including direct gateway and the launcher's fresh
workspace helper, must acquire this same claim before enumerating or creating
native state and retain it until the native lane is durably established or
admission fails. A first legacy-cache creator holds the same claim from its
identity-bound root check through the exclusive cache creation; it refuses if
native state is present or ambiguous. An existing valid legacy cache follows its
existing behavior, and explicit fresh bindings keep precedence.

For an absent final root, create it exclusively as a private directory, reopen
and identity-bind it before attempting the claim; if another owner wins the
claim, revalidate its result under the held claim. A pre-existing empty root is
opened and identity-bound without reclassification. Recheck the named root
against the held handle before publication. The first claimant may leave only
its normally permitted native or legacy state; a process death releases its OS
claim, and any partial or ambiguous existing state is refused under existing
rules without cleanup or adoption. A legacy winner is not relabeled as native;
a native winner blocks new legacy creation. No assumption is made about
unmanaged writers or hostile concurrent replacement.

The directory-handle claim is not yet proven portable. Before product code,
a separately reviewed generated-only native control must verify real exclusive
contention, nonblocking refusal, release after normal close and forced process
exit, identity binding and no persistent entries on Linux and Windows x64 and
ARM64. Unsupported or ambiguous host behavior blocks this protocol; it must not
silently fall back to an unlocked check. If the primitive cannot meet the
contract on a required host, revise the architecture rather than claim parity.
The control is no product, migration, loader or release evidence.

The exact 0dc12d25 generated baseline distinguishes launcher with absent
workspace and direct gateway with existing private empty workspace as valid
native-first controls. Launcher with an existing empty workspace and direct
gateway with an absent workspace already refuse; preserve those behaviors and
do not turn them into new supported inputs. Eight unforced overlaps observed a
client-first result only and do not prove either ordering under forced pauses.

The generated control's temporary-directory constructor supplies a pathname;
an indistinguishable substitution before its first no-follow open is outside
its evidence. The test is limited to an exclusive generated runner root with no
unmanaged writers. Child probes must use a capability inherited from the held
generated root, not accept a caller-selected path; a direct invocation without
that capability must refuse and leave an existing root untouched.

This control is authorized only through its reviewed parent runner, which
creates the root and supplies its held capability. A separately invoked child
with a caller-forged inherited handle is outside the control's admission
boundary; the negative test proves only that a pathname without that capability
is refused. Do not claim that arbitrary direct invocation is prevented. The
control must never be pointed at user data or used as product authority.

## P6 · Prior dispatcher skew and rollback boundary

A separate generated #2756 skew trial observed that the current-develop
0dc12d25 dispatcher, when run against a cleanly stopped #2772 fresh root,
can create a legacy cache lock and cause a later fresh-owner restart to refuse;
its informational version path left restart intact. A prior state reader is
not a prior dispatcher and does not cover that mutation. The proposed shared
claim applies only to participating binaries; an older dispatcher that does not
acquire it remains outside that guarantee. Preserve that original result and all
existing state. Do not silently remove the lock, migrate, adopt or infer safe
rollback. #2772 remains draft until an independently reviewed compatibility
and custody disposition addresses the skew; any general prior-client claim
requires actual prior-dispatcher execution, not reader-only evidence.

## P7 · Windows generated claim failure attribution

The original three-host run 53082256470 passed Linux x64 but failed both
Windows jobs before emitting a receipt; its redirected Cargo output was
private to the ephemeral runners. The separately retained corrected ARM job
164437912042 emitted only `control-failed` and did not identify a cause.
Neither result proves Windows directory-claim support. Preserve both runs and
the separate Linux ARM64 receipt.

A separately reviewed Windows x64/ARM64 generated-only diagnostic may retain
the same exclusive generated directory, held-handle, contention, crash,
normal-release and identity checks while reporting fixed phase and error
categories from private test output. It must not weaken assertions, alter host
permissions or runner policy, use existing data, expose paths or raw logs, or
turn a partial observation into success. A missing, unknown or malformed phase
is unavailable. Exact test-only instrumentation, workflow and negative parser
controls require distinct review before execution. Product implementation and
host portability remain gated on the actual native outcomes and P4/P5 proof.

## P8 · Windows diagnostic prerequisite attribution

The P7 ARM job 164478418382 failed in prerequisite validation before its
generated control; no cause or control result was recorded. A separate,
reviewed ARM-only checkout/toolchain probe may report closed exact-commit,
clean-worktree, native rustc-host and pinned Git-blob/worktree line-ending
categories. It must not run the claim test, expose raw output, infer a Windows
claim result or modify runner policy. Preserve P7 and all earlier failures.
Any correction to exact-byte checks must retain source binding, distinguish
Git blob from worktree bytes, and receive review before a new control run.

## P9 · Exact LF checkout for claim controls

The separate P8 ARM run 53115849208 reported matching pinned Git blobs,
clean checkout and expected native rustc host, while both checked-out test
files used CRLF. The exact-byte P7 prerequisite therefore could not accept
those worktree bytes. Preserve that observation separately; it did not execute
or qualify the claim.

A reviewed correction may set scoped `text eol=lf` attributes only for the
original and instrumented claim tests, preserving their exact Git bytes and
existing hash gates. Verify checkout behavior and diagnostic parity with
controlled LF/CRLF simulations before pushing the exact reviewed workflow
trigger. The subsequent Windows generated controls remain separate outcomes.

## P10 · Windows ephemeral mutex alternative (architecture review)

The generated Windows ARM64 P9 run 53116098649 passed its source and host
prerequisites but the parent directory lock returned OS error 87; it did not
establish a claim. The exact fs2 0.4.3 Windows path was independently traced
to LockFileEx for that operation. Preserve this result and the still-separate
x64 outcome; do not treat an error as acquisition or extrapolate all Windows
filesystem behavior.

A candidate Windows alternative is a named, non-file kernel mutex keyed by the
held no-follow directory's physical volume and file identity, used by both the
native owner (including direct gateway) and legacy client before any new state
is published. Recheck the named path against the held directory under the
claim and preserve all existing root admission and fresh/historical cache
precedence. It must create no persistent workspace entry, never grant broader
filesystem or synchronization-object authority, and fail closed on uncertain
identity, object type, security descriptor, namespace, wait or release results.
The global-versus-session namespace, same-principal cross-session access,
object DACL and identity collision/reuse behavior require concrete review and
actual supported-host evidence before product code. Existing nonparticipating
binaries remain outside the claim; no rollback or migration is implied.

Treat an abandoned mutex only as ownership requiring full state/identity
revalidation; never adopt or repair an ambiguous partial root. Preserve
thread ownership on release, forbid or correctly account for same-thread
recursive acquisition, and never release from a different thread. Generated
controls must cover both native/client winner orders, independently opened
same-identity handles, different roots, same-thread recursion, wrong-thread
release refusal, normal exit, forced death/abandonment and uncertain-state
refusal, including all supported session/security contexts and Windows x64 and
ARM64. Other supported hosts need their own reviewed claim proof. The concrete
protocol, Win32 object access policy and test-only implementation require
distinct architecture and exact-candidate review before any native run or
product change; unavailable properties block the design without fallback.

## P11 · Windows mutex mechanics, generated observation only

A separately reviewed generated-only native control may observe a Windows
named mutex under an exclusive private test root before any product use. It
must bind its deterministic test name to the held physical root identity and
use an explicitly verified current-owner-only non-inheritable object DACL;
unknown object type, access, security descriptor or identity refuses. Use no
persistent workspace lock and no broader permissions. The control may use the
session namespace only to study mechanics; that is not cross-session proof.

Observe independently opened same-identity contention and different-root
independence; same-thread recursive wait and balanced release; wrong-thread
release refusal; normal holder exit; and forced owner death/abandonment with
read-only root revalidation and ambiguous-state refusal. Record fixed closed
outcomes, no paths or raw error text, and retain failures separately on Windows
x64 and ARM64. This control cannot establish native/client integration,
cross-session scope, crash-safe empty-root history, launcher/gateway handoff,
old-dispatcher compatibility or product authority. Exact source, DACL policy,
child custody and workflow require distinct review before any native run.

## P12 · Limits of generated mutex state observations

The P11 mechanics snapshot must distinguish generated directories and files,
refuse reparse points and multiply linked files, and compare fixed generated
names, object identities and bytes at both observations while the root handle
remains bound. Its injected unknown root entry demonstrates refusal of that
specific generated ambiguity only. Endpoint comparisons do not prove the
absence of transient changes or establish complete physical/security custody
of descendants; do not label them as such. Product-state/ACL validation and
all P10 interruption, handoff and cross-session obligations remain separate
blockers even if the generated mechanics pass. Exact test code and workflow
still require review before native execution.

## P13 · Generated mutex failure attribution

The separately reviewed P11 ARM64 run 53118353652 passed source, native host
and parser controls, then returned an unavailable mutex observation. Preserve
that receipt and the independent x64 result; neither identifies the failing
operation. A separate generated-only diagnostic may distinguish native build,
test start, fixed mechanics stages and closed receipt failure using fixed
allowlisted markers and bounded output. It must preserve the exact P11 control
semantics and source binding, emit no paths or raw error text, refuse missing,
duplicate or out-of-order stage records, and never turn incomplete execution
into success. The original session-only, generated-root and no-product-claim
limits remain. Review the exact instrumentation, parser, parity controls and
workflow before any further native execution.

## P14 · Independent-child stage attribution

The P13 ARM64 run 53118793376 reported the independent-child stage after the
preceding generated setup. It does not identify a failed handle transfer or
any other cause. A separately reviewed diagnostic may split this generated
step into capability duplication, spawn, child capability receipt, directory
identity/reopen, child mutex creation, acquisition and release, and parent
signal/exit observations. Child output must be forwarded only as fixed closed
labels, with missing or malformed sequences unavailable; preserve all prior
checks, generated custody and failure evidence. A stage reached is not proof
that its operation succeeded. Exact implementation, parity limits and workflow
require distinct review before native execution.

## P15 · Child directory reopen return attribution

The P14 ARM64 observation reached the child directory reopen call but did not
establish its return or cause. A separately reviewed generated-only follow-up
may report the fixed return categories for that call: success, selected numeric
Windows errors 5, 6, 32 and 87, and other/unavailable. No raw system text,
paths, changed access flags, retry or product inference is permitted. Preserve
all existing identity, sharing and failure checks and prior receipts. Exact
instrumentation and closed parser require independent review before execution.

## P16 · Inherited-directory mutex mechanics

The P15 ARM64 generated observation reported error 5 from ReOpenFile. Preserve
that result and do not infer a general access policy cause. A separately
reviewed generated-only mechanics control may derive mutex identity directly
from the inherited held no-follow directory handle, after verifying it is an
ordinary directory and reading its physical identity. Retain original root
sharing, object DACL, generated isolation, contention, recursion, release,
abandonment and root revalidation checks. This tests independently opened
mutex objects with a duplicated inherited directory handle; it does not prove
independently reopened directory objects, cross-session access, product
arbitration or P10 handoff/interruption requirements. Exact implementation,
negative controls and native workflow require independent review before trial.

## P17 · Inherited-directory mechanics on x64

The P16 ARM64 generated run 53120399363 reported the complete inherited-handle
mutex mechanics observation. A separately reviewed exact-source Windows x64
run may use the same control and closed receipt, retaining all original host,
source, DACL, stage and failure gates. It remains session-local generated test
evidence; P15 independent reopen denial and all P10 product, cross-session,
interruption, independently opened-directory and handoff obligations remain
separate. Exact x64 workflow and trigger require independent review first.

## P18 · Attribute-only independent directory reopen

P15 observed access denied for the generated child's GENERIC_READ reopen;
P16 observed mutex mechanics using the inherited directory handle. A separate
reviewed generated-only control may test reopening the same held ordinary
directory with FILE_READ_ATTRIBUTES, the access needed by the existing physical
identity query. Keep the no-follow flags, share modes, held/named identity
checks and every mutex, failure and cleanup gate unchanged. No broader ACL or
host policy changes, access retry, fallback or product authority follow. The
result is limited to this requested access and generated fixture, and does not
resolve cross-session, interruption or owner handoff requirements. Source,
negative controls and both host workflows require distinct review before trial.

## P19 · Generated named independent directory open

P18 ARM64 also observed access denied for attribute-only ReOpenFile. This is a
result for that API and fixture, not proof that independent directory handles
are unavailable. A separate generated-only candidate may open the exclusive
fixture's named root with the existing no-follow directory flags and unchanged
sharing while retaining the original root and parent directory handles. The
child must receive the generated path and held root/parent capabilities, bind
named and held parent identities before and after the open, and bind the newly
opened root to the original held root identity before and after mutex use.
Reject reparse, non-directory, identity, access, sharing or uncertain custody
results; never substitute user paths, broaden rights or adopt existing state.
Compare only under an exclusive generated-runner/no-unmanaged-writer premise.
All mutex and cleanup controls, closed outcomes and failure evidence remain.
This is not product arbitration, cross-session, crash history or handoff proof.
Concrete path/capability transport, negative controls and workflow require
independent architecture and exact implementation review before native trial.

## P20 · Generated named-open mechanics on x64

The P19 ARM64 generated run 53121341494 reported complete named-open mutex
mechanics. A separately reviewed exact-source Windows x64 run may repeat that
control with the same source, identity, no-follow, host and failure gates.
Both results remain exclusive generated-runner observations; prior ReOpenFile
failures, cross-session, product arbitration and interruption/handoff limits
remain distinct. Exact x64 workflow and trigger require independent review.

## P21 · Generated Global-namespace mechanics

The reviewed P19 ARM64 control established only session-local named-open mutex
mechanics. A separate generated-only observation may substitute the Windows
Global namespace for the Local test namespace, retaining exact held
parent/root identities, ordinary-directory checks, explicit current-owner-only
object descriptor, no-follow/share, contention, recursion, release and failure
gates. Its same-session result does not prove cross-session access, product
arbitration, crash history or launcher/gateway handoff. Never change host
policy or object access rights to make a control pass. Exact source parity,
workflow and native trial require distinct review first; retain all prior runs.

## P22 · Read-only selection before first publication

A concrete shared-claim implementation must classify the held, identity-bound
root without mutation before first native initialization or first legacy cache
creation. Native, partial or ambiguous state refuses new legacy cache; do not
use an API that acquires a mutating lease or performs recovery as a classifier.
A verified existing historical cache preserves its existing selection behavior,
and explicit fresh bindings retain precedence. Preserve the established
absent/empty admission differences for launcher and direct gateway. All claim
participants must keep physical identity bound and revalidate under ownership
through publication; no claimant may adopt an uncertain interrupted root.

Before product implementation, separately review the classifier's exact
state/precedence rules, native/legacy winner protocol, absent-root creation,
launcher-to-gateway handoff and cross-host primitive. Generated controls must
prove classification itself performs no writes for native live/stopped,
historical, empty, absent, partial and uncertain roots, plus real dispatcher
and native admission behavior. No existing root, service data or old dispatcher
may be repaired, reinterpreted or silently cleaned. Exact architecture and
implementation require distinct review; no unresolved mutex evidence is waived.

## P23 · Generated read-only native-marker baseline

As a test-only prerequisite, a reviewed generated fixture may exercise a Rust
read-only native-marker observation matching the existing legacy JS refusal
baseline: a redirected or non-directory `.service-lasso` refuses, as does the
presence of `native-state`, `native-instance.json`, or
`native-instance.pending.json` without parsing those entries. Compare held
identity and complete generated fixture contents before and after observation;
include actual generated native workspaces, empty roots, legacy-shaped roots,
malformed markers, and redirected/partial cases. An absent or unreadable root
must remain unmodified. This is no product classifier, existing-cache validity,
shared claim, concurrent initialization, old-dispatcher, handoff or cross-host
qualification. Exact implementation, native controls and workflow require
distinct review; never point this generated-only control at user data.

## P24 · Windows generated marker subset

A separately reviewed Windows ARM64 generated control may run the P23 actual
native, empty, legacy-shaped, malformed-marker and non-directory cases with
held root identity and before/after generated tree observations. Because P23's
redirected and unreadable controls are Unix-only, report those Windows cases as
unavailable, never as passed. A successful test process must prove the intended
single test ran, and its fixed receipt may state only the covered subset. This
is test-only, not product selection, mutation freedom under concurrent writers,
Windows ACL custody or shared-claim qualification. Exact source/workflow and
closed output require distinct review before native execution.

## P25 · Windows generated redirected-marker control

A separate reviewed Windows generated control may attempt to create a
redirected `.service-lasso` using the standard OS symlink API inside a fresh
private fixture, then require the read-only marker observation to refuse and
preserve both the link and generated target snapshot. If host policy does not
allow creation, report unavailable without changing privileges or retrying.
Windows unreadable-root evidence remains separate. This is not a product,
concurrent-writer, general reparse or ACL-custody claim. Exact code, cleanup,
closed receipt and native workflow require independent review before execution.

## P26 · Generated atomic directory publication prerequisite

Before any atomic-publication product design is accepted, a separately reviewed
native generated-only control may test same-volume nonempty-directory publication
into an absent destination using a platform no-replace primitive, and refusal
against an existing destination. Bind the generated source and both parent
identities before/after, verify the published physical identity and complete
fixed inert contents, and prove collision leaves source and target unchanged.
Observe separately interrupted preparation before publication and an ambiguous
or failed publication without adoption or deletion. Use only newly generated
private fixtures, no host-policy or rights expansion; preserve or remove only
fixture objects whose ownership and exact identity are verified, otherwise
report cleanup unverified. A successful syscall alone cannot establish durable
publication, crash recovery, real lane construction, empty-root identity,
launcher/gateway handoff, product authority or rollback. Concrete host APIs,
handle sharing, control code and native workflow require distinct review before
execution; unavailable or unsupported filesystems remain refusal.

## P27 · Generated prepublication interruption

A separately reviewed Linux generated-only control may observe one owned
prepublication child terminated after creating an inert staged sentinel through
a held inherited source-parent capability but before any final publication.
Hold and revalidate the generated root and parents, wait for the exact child,
check the staged bytes/identity and unchanged absent final name, and report
uncertain cleanup as unavailable. The child launches no descendants and receives
no user workspace or final path. The exclusive generated-runner/reviewed-child
premise excludes caller-forged handles and unmanaged writers. This is not a
during/after-rename, durability, product orphan-cleanup, cross-session or handoff
proof. Exact source, timeout, capability custody, wrapper and native execution
require distinct review before running; Windows requires separate design.

## P28 · Generated postpublication interruption

A separately reviewed Linux generated-only control may observe one owned child
terminated after a held-relative no-replace directory rename has returned and
signaled completion. The parent must hold the generated source directory before
release, wait for that exact child, and recheck source absence, destination
identity and generated bytes plus root/parent custody. All pipe, deadline and
cleanup failures remain unavailable; only verified known generated fixtures
may be cleaned under an exclusive no-unmanaged-writer premise. Direct forged
capabilities are outside the reviewed runner boundary. This observes exit after
syscall return only, not interruption during rename, power loss, product orphan
cleanup, cross-session or launcher/gateway handoff. Exact code and wrapper need
distinct review before native execution; Windows remains separate.
