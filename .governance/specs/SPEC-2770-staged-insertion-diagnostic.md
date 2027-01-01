# SPEC-2770-SI: held-relative inert rename diagnostic

Active / Development, generated-only prerequisite for #2770. This supplements
SPEC-2770-WP and does not authorize product behavior, migration or release.

The existing WP-6 branch `f4b934e5b8e35b393b5dd1d279c6f84256eb5850`
ran on both Windows hosts in run 52957009032. Both stopped at the ordinary
collision control with invalid-parameter; held identities were revalidated and
attempted-root cleanup verified. Preserve those receipts and fixtures. This
observation does not establish why the call failed or whether staging insertion
is possible.

SI-1. Before testing a strict final parent, independently compare the documented
Win32 FILE_RENAME_INFO and native FILE_RENAME_INFORMATION single-component,
held-directory-relative no-replace operations in fresh ordinary owned directories
on hosted ephemeral Windows x64 and ARM64. Use separately generated source and
collision files per case; retain original no-follow DELETE-capable handles,
verify exact held/named identity, type, single-link state, bounded bytes and
namespace before and after. Vary only the specified call form; never substitute
an absolute path, replace a destination, alter host policy or adopt an existing
object. Treat unexpected success in the collision case as failure and revalidate
both original handles and contents before any cleanup. Document buffer layouts,
lengths and zero termination against the platform declarations; do not report
raw paths, identities, tokens or errors.

SI-2. Capture fixed call outcomes (success, collision, access-denied,
sharing-violation, invalid-parameter, other), case start/completion and verified
or uncertain cleanup separately. On any ambiguity retain the generated fixture;
only dispose positively identified, owned objects through their original handles,
verify empty parents and absence, and never recursively delete a replacement.
A call returning invalid-parameter is not proof of destination collision. Run no
image, mapping, executable or user data. Native trials require independent review
of the exact spec and implementation before execution.

SI-3. Only a successful ordinary held-relative collision and absent-target control
may justify a separately reviewed strict-parent experiment. Any successful result
is bounded API behavior only: it does not establish staging immutability, an absence
of older writers, image/loader custody, Windows client execution or installation
qualification. Preserve prior failures; no retry until success or inference of a
historical cause. No separate workspace substitutes for same-root qualification.

References: Microsoft FILE_RENAME_INFO and FILE_RENAME_INFORMATION API documentation.

## SI-4 · Strict-parent native insertion observation

The native held-relative ordinary controls in run 52962659923 completed on
Windows x64 and ARM64: existing destination returned collision, absent-target
insertion succeeded and subsequent collision refused, with verified cleanup.
Win32 calls returned invalid-parameter. Preserve both receipts separately.

A separately reviewed implementation may use the successful native call form in
new generated-only hosted ephemeral roots to observe the WP-3 protected strict
Owner Rights parent (`D:P(A;;GRGX;;;OW)`), with a separately generated WP-4
ADD_FILE parent as a control. Recheck an ordinary no-replace collision in each
host trial before either strict case. Create parents and inert staged files with
their final descriptors at creation, retain original held no-follow handles and
verify protected DACLs and exact held/named identity, bounded bytes, single link
and expected namespace before and after each operation. No descriptor changes,
replacement, user data, executable image, process, mapping or host policy change.
If insertion succeeds, test a separately held colliding staged object against the
inserted object; if denied, record collision unavailable. Use fixed path-free
outcomes and verify cleanup only of identified originals by held authority;
retain uncertain fixtures. Re-review exact implementation and workflow before
native execution. Results are bounded rename observations only and confer no
product or loader authority; do not infer a historical cause or repeat failures
until success.

## SI-5 · Bounded architecture decision after strict-parent observation

ARM64 run 53069281929 at 94554dd6 reports native ordinary collision refusal,
strict-parent insertion access-denied, ADD_FILE-parent insertion allowed and
final collision refused, with both generated roots verified cleaned. This rules
out reporting successful strict-parent insertion for that observed call and
host. It does not prove the reason for the denial. The x64 twin remains pending
and must be assessed independently; no result on one host substitutes for the
other. Preserve the prior WP-5 missing creator WRITE_DAC and all earlier failed
or uncertain evidence.

The next bounded action is a review-only architecture comparison of any
candidate that retains the unchanged strict parent and existing authority, with
no host-policy change, extra permission or user data. Record whether a concrete
primitive and its custody assumptions can be independently tested; if none is
identified, keep Windows fresh initialization blocked. ADD_FILE success and
cooperative #2804 arbitration are not proof of a sealed namespace. Any further
native execution requires a new explicit scoped specification and distinct
review; no image, loader, client, installation or release authority follows.

## SI-6 · Two-host result and next feasible boundary

The x64 receipt for run 53069281929 matches ARM64: the ordinary collision was
refused and revalidated, strict-parent insertion returned access-denied, and the
ADD_FILE control inserted and refused its final collision; both generated roots
were verified cleaned. Neither host establishes the denial's cause or a safe
loader handoff.

The selected near-term architecture is to retain the existing fail-closed
Windows behavior and keep #2772 draft; do not introduce ADD_FILE, WRITE_DAC,
privileged tokens, unlocked staging or an unverified path-based execution.
Pursue #2804 only as an independent preservation prerequisite, subject to its
own reviewed shared-claim host proof. It does not qualify same-root execution,
sealed namespace, image identity or loader dependencies. No positive Windows
fresh initialization is claimed. A future alternative must first identify a
concrete, independently reviewable primitive that maintains the strict parent
and existing authority; until then the Windows portion remains blocked.

## SI-7 · Review-only split provisioning alternative

The draft's fresh external cache and its per-launch sealed execution image are
distinct: Linux initializes the cache before later preparing and sealing an
image. An empty cache itself is not the sealed image parent. A candidate product
split would explicitly provision and bind an empty external private cache before
native workspace population, retaining writable-cache semantics, while refusing
Windows client acquisition/launch until a separately verified image handoff
exists. It does not require inserting an image into an already sealed parent at
provisioning time, but also does not establish later image custody, loader
dependencies, offline reuse or completion of #2770.

This is review-only. Windows physical binding, existing rights, interruption,
prior-reader compatibility and cleanup remain unproven; no access-right change,
automatic migration, user-data operation or native trial is authorized by this
note. Compare the partial user-visible behavior with existing fail-closed
semantics and #2804 before any implementation decision. #2772 remains draft.

## SI-8 · Prior dispatcher skew

A generated #2756 trial observed that a 0dc12d25 dispatcher can create a
legacy cache lock against a cleanly stopped #2772 fresh root and cause the next
fresh-owner startup to refuse. An informational version call preserved restart.
The earlier prior state-reader proof did not exercise that dispatcher. The
participating-owner proposal in #2804 does not bind old dispatchers, and no
implicit deletion, migration or rollback repair is authorized. Retain the
original evidence and keep #2772 draft until a reviewed custody and compatibility
disposition covers this skew; no native image or loader inference follows.

## SI-9 · Linux sealed execution refusal attribution

The generated 226da3ae public-acquisition trace records successful fresh-image
sealing followed by execve EACCES for CLI help/version and TUI help in both
selected-root cases. Legacy help succeeded, while the TUI version response was
launcher-only. Public acquisition and sealed bytes are not proof that connected
clients execute. Preserve those observations and the prior-dispatcher skew.

A separately reviewed generated-only diagnostic may record closed, bounded
facts about the exact calling host and namespace, the sealed image's creation
flags, mode and seals, and relevant execute-policy/mount observations at the
original failure boundary. It must preserve original arguments, process
custody and error, use no user data, and emit no paths, credentials, raw logs or
unbounded environment. It must not modify host policy, remove a seal, use an
unsealed fallback, change executable permissions or infer a cause from EACCES
alone. Unknown or unavailable evidence stays unknown. Compare source and
artifact identities explicitly; a fresh exact-candidate proof and native host
coverage remain separate. Distinct review is required before execution.

A separately reviewed generated Linux x64 context run of 226da3ae recorded one
ordinary CLI help refusal and an unchanged fixture. The controller context
reported memfd_noexec 0, a noexec proc mount and NoNewPrivs 1; child policy,
image mode and seals were unavailable. These observations do not establish the
cause of the refusal or qualify client execution. The first unavailable setup
attempt and the separate successful context receipt are retained independently.

## SI-10 · Proposed hosted Linux connected-client proof

An additive issue-scoped hosted Linux x64/ARM64 proof may use the existing
native package lane as a source of the exact verified #2772 candidate archive,
its matching generated service fixture and separately pinned CLI/TUI assets.
It must create fresh private roots, explicitly initialize the empty external
cache, start the real owned runtime and demonstrate a successful connected CLI
and an actual attached TUI, then cleanly restart the same native owner and
prove both cache reuse and retained service data identity. Bind source, archive,
client asset and host identities in a closed receipt; do not treat help or the
launcher-only TUI version as connected execution. Preserve every existing
package and custody assertion and all failed local evidence.

This is a proposal only. A concrete fixture, terminal/custody design and
workflow require distinct review before any trigger or execution. The proof
must use generated roots, retain uncertain failures and redact credentials,
paths and raw terminal output. It does not authorize user-workspace migration,
Windows execution, release or a substitute for the unresolved old-dispatcher
compatibility boundary. #2772 remains draft until its complete acceptance.

SI-10 requires exact archive and extracted image hashes on each host, ordinary
launcher dispatch for acquisition, and reuse with network access absent. After
the original owned process tree has exited, start a verified new owner against
the same workspace and prove stable workspace/service data identity, rather than
claiming the same process survived. The TUI proof must directly observe the
generated service rendered in an attached terminal and a clean terminal exit.
Distinguish published Node CLI from Rust CLI when selecting public assets. A
concrete fixture and workflow still require distinct review before execution.

## SI-11 · Closed PID-control phase attribution

The separately reviewed SI-10 run 53100217184 reached the first generated
PID-adoption control on Linux x64 and ARM64; both reported unavailable. Neither
parent-death control nor client execution ran. Preserve both closed receipts,
logs and the earlier setup failures. The outcome alone does not establish a
runner policy, failing syscall, or product cause.

A separately reviewed test-only diagnostic may run the same exact pinned
PID-adoption control in new generated native Linux fixtures while recording
only allowlisted control phases and closed errno categories. Observation hooks
must preserve the original namespace operations and failure behavior, never
change host policy or permissions, and must not execute a client. Use fixed
source hashes, native x64/ARM64 host identification, bounded closed receipts,
and explicit unavailable outcomes for missing or ambiguous phase data. No raw
paths, logs, environment, credentials or generated file contents may be emitted.
The diagnostic is not a replay credit, isolation bypass, product qualification,
or reason to relax SI-10's whole-tree and network requirements. Preserve each
failure independently. Exact implementation and workflow require distinct
review before any execution.

The SI-11 run 53101105273 observed the same closed sequence on standard 24.04
x64 and ARM64: user-namespace creation passed, then the setgroups write returned
EACCES. Neither PID1 nor a client ran. Artifacts 18386167158 and 18386146928
retain the separate closed observations. This identifies the failed setup step,
not a client execution cause or product qualification.

## SI-12 · Supported stock runner prerequisite observation

The separately reviewed SI-11 ARM64 observation on the standard 24.04 image
recorded successful user-namespace creation followed by setgroups EACCES; no
PID1 or client executed. Preserve that receipt and the earlier SI-10 outcomes.
The repository exposes no self-hosted runners in the read-only inventory; no
custom runner access is inferred.

A separately reviewed, generated-only prerequisite observation may run the
same pinned SI-11 phase diagnostic on GitHub's supported standard
`ubuntu-22.04` and `ubuntu-22.04-arm` hosted images. It must use their normal
configuration and access, make no host policy or permission changes, launch no
client, and retain closed host-specific results. Unknown availability or denied
operations remain unavailable. These results do not replace 24.04 observations,
qualify a product or release, or authorize bypassing a runner restriction.
Exact workflow and trigger need independent review before execution.

## SI-13 · Fresh connected proof on a supported stock host

SI-12 observed the reviewed generated PID-adoption prerequisite on stock
Ubuntu 22.04 x64 (run 53101500185, artifact 18385812926); the result is distinct
from the 24.04 setgroups refusals and carries no client qualification.

A separately reviewed SI-10 connected-client proof may use that stock 22.04
x64 image without changing its configuration, only after the same pure and
native PID controls pass in the proof job itself. Preserve every SI-10 source,
archive, image, attached terminal, full-tree, network, data-identity and receipt
requirement. Stop on first unavailable or failed control, retain the result,
and never treat a generated 22.04 observation as 24.04, ARM64, Windows, old
client compatibility, installation, or release evidence. Exact workflow and
trigger require distinct review before execution.

## SI-14 · Fresh connected proof on stock ARM64

SI-12 independently observed the same generated PID-adoption prerequisite on
stock Ubuntu 22.04 ARM64 (run 53101500185, artifact 18385818567). This remains
separate from the 24.04 ARM64 setgroups refusal and is not client evidence.

A separately reviewed ARM64-only SI-10 connected-client proof may use the
normal stock 22.04 ARM64 host after both pure and native PID controls pass in
that proof job. All SI-10 source, archive, image, terminal, full-tree, network,
service-data and receipt requirements remain mandatory. Preserve the separate
x64 proof and all prior failures; this does not establish 24.04, Windows,
old-dispatcher compatibility, installation or release qualification. Exact
workflow and trigger require distinct review before execution.

## SI-15 · First-owner stage attribution

The separate SI-13 stock Ubuntu 22.04 x64 run 53102586581 passed both PID
controls but reported first-owner unavailable with cleanup unverified (artifact
18386517988). No client result follows; preserve this and all prior failures.

A separately reviewed generated-only x64 diagnostic may replay the exact
pinned first-owner setup under the same source, fixture, Python, namespace,
capability and custody conditions after the same PID controls. It may observe
only allowlisted owner start, readiness, context, service, custody and cleanup
stages and closed error categories. Preserve the original primary failure when
cleanup also fails. It must not launch a client, retry a write, expose raw logs,
paths, credentials or fixture contents, alter host policy, or infer a cause from
an unavailable result. A failed or ambiguous cleanup stays unverified. This is
attribution only, not client, product, compatibility or release qualification.
Exact implementation and workflow require distinct review before execution.

## SI-16 · Initialization attribution on stock ARM64

The separate SI-14 stock 22.04 ARM64 run 53102586625 passed both PID controls
but reported initialization unavailable and cleanup unverified (artifact
18387595336); no client ran. Preserve it independently of the x64 first-owner
failure and all prior results.

The reviewed SI-15 no-client stage diagnostic may also run on the matching
stock 22.04 ARM64 host and exact ARM64 source/build fixture. It must include an
explicit initialization outcome before owner stages, retain the same namespace,
capability, source and custody requirements, and preserve primary and cleanup
observations separately. Missing stage data stays unavailable; no product,
client, host-policy, compatibility or release conclusion follows. The exact
updated implementation and both-host workflow require distinct review before
execution.

## SI-17 · Closed libc compatibility observation

Separately recorded ELF inspection for the exact 226da3ae artifacts reports a
non-weak GLIBC_2.39 version need for the ARM64 launcher, gateway and custodian;
the corresponding x64 2.39 need is marked weak, while both APIs require 2.34.
Stock Ubuntu 22.04 supplies glibc 2.35. This build/target mismatch is relevant
to distribution compatibility, but the earlier unavailable receipt alone does
not establish the observed initialization failure's cause.

A separately reviewed SI-15/16 diagnostic may report the bounded controller
libc version inside its existing PID1 namespace and classify only the exact
GLIBC_2.39-missing loader message from private bounded initialization stderr.
Never emit raw stderr, paths or credentials, and do not claim a failed target
loaded the controller's libc. Preserve earlier receipts and every source,
namespace, custody and no-client boundary. This is not permission to modify
host libraries or settings, relax isolation, or infer platform/release readiness.
Exact updated implementation and workflow require distinct review before run.

When owner cleanup returns `owner_tree_changed` because the complete tree was
never observed, classify that as incomplete tree observation. Do not call it
an observed tree mismatch; preserve any earlier primary failure separately.

## SI-18 · Closed x64 readiness attribution

SI-17 run 53104606606 recorded controller glibc 2.35 on both stock 22.04 hosts.
The ARM64 initialization reported the fixed GLIBC_2.39-missing loader
classification; x64 initialization, owner spawn and owner custody passed, but
owner readiness returned other and the complete tree was never observed. Both
PID controls passed and neither client ran. Preserve both partial receipts and
all earlier failures.

If separately reviewed, a no-client generated x64 diagnostic may additionally
classify only the pinned readiness helper's fixed timeout, frame and origin
errors; observe owner exit non-destructively through its held pidfd as running,
zero, nonzero, signaled or unavailable; and classify only fixed loader or
launcher messages from bounded private owner stderr. Do not reap or replace a
held process to obtain a result, expose raw stderr or paths, alter product
arguments, environment or host policy, or treat a classification alone as a
root cause. Primary and cleanup/containment outcomes remain separate and all
SI-15 custody, source and isolation gates remain mandatory. Exact updated code
and workflow require distinct review before execution.

## SI-19 · Newer stock ARM64 prerequisite only

GitHub lists standard ubuntu-26.04-arm among supported hosted labels. A
separately reviewed no-client prerequisite observation may run the pinned
SI-11 adoption control on that stock ARM64 image with its normal configuration,
record a closed controller glibc version and retain its own receipt. It must
not modify libraries, permissions or host settings, weaken isolation, or
replace the 22.04 GLIBC_2.39 loader failure and 24.04 setgroups denial. No
connected-client, product, installation or release qualification follows.
Exact workflow and trigger require distinct review before execution.

The separately recorded 12-image ABI inspection also reports a non-weak
GLIBC_2.39 need in the pinned ARM64 Rust TUI image, while the inspected Rust
CLI images require 2.34. Rebuilding only Core for the 22.04 baseline therefore
cannot establish compatibility of the original ARM64 client path. Preserve the
exact client and Core artifact identities and verify any supported host or new
candidate independently; do not substitute libraries or weaken isolation.

## SI-20 · Separate ARM64 source-built compatibility candidate

Stock ARM64 22.04 supports the generated PID-adoption prerequisite but the
original 226da3ae Core and pinned Rust TUI artifacts require GLIBC_2.39. Stock
24.04 and 26.04 ARM64 returned setgroups EACCES for that prerequisite. None of
these observations permits changing host policy or treating an unexecuted
client as qualified.

A separately reviewed feasibility study may build new, unpublished ARM64 Core
and TUI artifacts on normal stock 22.04 from exact independently verified source
revisions 226da3aee5042725c6b0a23f7a92ddd2159bf30d and
378f5e462b4eaef8108e9d4a6fbd6e209011de70, respectively, with locked,
source-bound toolchains and generated private inputs. Verify both artifact
inventories, per-image digests, target ABI version needs and all relevant
existing build and custody assertions before proposing any connected trial.
A generated fixture may bind new artifact hashes explicitly; it must never
replace, relabel or infer success for the original published artifacts.

The reviewed feasibility candidate must preserve the canonical generated TUI
archive checks, including launcher version, Rust help, attached terminal and
changed-companion refusal, in isolated private generated fixtures. No user
workspace, library or runner policy modification, publication, deployment or
release is authorized. Any concrete candidate, source/build binding and trigger
require distinct review before execution; a subsequent connected proof remains
separate and all SI-10 isolation and identity gates remain mandatory.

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

## SI-22 · Attribution before owner custody

SI-21 run 53108885260 separately observed initialization and spawn pass, then
owner custody fail ENOENT before readiness; its existing readiness-only stderr
and exit observation did not run. Preserve that receipt and do not infer why
the owner disappeared.

A separately reviewed no-client x64 observation may hold a pidfd for the
unreaped directly spawned owner immediately after spawn and report its fixed
exit and bounded stderr categories for any subsequent primary failure,
including custody failure. An unavailable pidfd must remain unavailable;
never substitute an unbound PID or infer a cause from a warning. Keep all
existing source, no-new-privileges, private PID namespace, bounded capture,
cleanup and no-release boundaries. Exercise actual callback custody-failure,
held/unavailable exit and closed stderr paths before any hosted execution.

## SI-23 · Observe distribution ancestor metadata

The pinned launcher validates every ancestor of the generated executable's
parent for no symlink, no group/other write and ownership by effective UID or
UID 0. SI-10 maps only the invoking UID in its generated user namespace; an
unmapped host-owned ancestor may have a different visible owner. This is a
hypothesis, not an attributed failure.

A separately reviewed no-client observation may check the generated home and
its ancestors from PID 1 after namespace entry, using no-follow metadata and
the same fixed admission predicates. Report only closed ownership/mode/type
categories or unavailable; do not emit paths or UID values, modify filesystem
metadata, change mappings, relax isolation, or assert causation. Preserve all
prior receipts and run pure predicate/error controls before native execution.

## SI-25 · Closed source-build phase attribution

The separate SI-20 ARM run 53109602480 passed both PID controls but returned
only unavailable from its source-build observation. Its receipt identifies no
failing build or ABI phase and provides no cause. Preserve it independently.

A separately reviewed generated-only follow-up may report fixed phase names
and pass/fail/unavailable categories for host/source checks, toolchain, fixture
and Core builds, Core archive and ABI checks, canonical Core qualifications,
TUI build/archive/ABI checks and the existing ordered PID reaping gates. Retain
an explicit outer containment completion/failure/timeout status. A missing or
incomplete sequence cannot be success. Do not expose raw paths, logs, errors,
terminal data or assets; do not change source pins, canonical tests, capability
drop, UID/mount isolation, PID custody or the original no-release boundary.
Test partial, timeout and malformed receipts before any hosted execution.

## SI-26 · Generated private-root connected proof proposal

The separately retained SI-23 hosted observation reported an owner mismatch
in the pinned launcher's ancestor predicates. A paired local Jammy comparison
also observed differing generated-root visibility, without establishing any
broader host conclusion. Preserve all prior results and the unchanged predicate.

A separately reviewed stock-runner proposal may place the generated proof
inside an additional private user/mount/PID namespace with an exclusively
created tmpfs filesystem root, using the stock runner's available unmodified
namespace facility. Map only the calling identity, observe and bind the same
UID and filesystem view across both owner/client phases, and require actual
no-follow ancestor predicates to pass before product execution. Bind the
exact verified source, generated fixture and original hosted archive read-only;
copy no existing user data. Expose only the minimum read-only interpreter,
loader, libraries and DNS/certificate inputs needed for the existing proof.
The generated mutable workspace, home and cache must remain in the private
root, with exact archive/image, PID custody, ECHILD, rendered TUI, restart,
network-absent reuse and service-data checks unchanged. No fallback to a less
isolated topology, host metadata changes, different asset, policy change or
release inference is permitted.

Before trial, separately review the concrete root transition, UID mappings,
mount and dependency roster, tool availability, child privilege drop,
source/fixture custody, failure output, teardown and negative controls. The
original PID controls must still pass inside the proposed topology. An absent
facility or denied namespace is unavailable, not permission to weaken it.

## SI-27 · Outer generated PID custody

The SI-26 private-root draft must account for bwrap partial starts, timeouts
and descendants, not infer complete cleanup from the bwrap leader's exit.
A separately reviewed outer sacrificial PID namespace may enclose the complete
bwrap driver, with PID1 and freshly mounted private procfs verified before any
child is launched. On every return, it must account for only that generated
namespace, signal remaining owned processes via held pidfds and bounded
rescans as needed, and prove ECHILD after reparenting. Successful observations
must still complete both original SI-10 gates and the outer gates. Failure or
unavailable containment remains unverified and must not count as success.
The host must wait for the held outer init on parent death or timeout; failure
to prove namespace teardown blocks execution. Review exact code and controls
for host/foreign-process exclusion, fork/reparent races, denied signaling,
partial start, surviving descendants, parent death and bounded timeout before
any trial. No host settings, product checks or release authority change.

## SI-28 · Atomically held outer namespace init

A worker that exits before its PID1 is identified leaves an unbound-init race;
SI-27 must not infer cleanup from a later PID lookup or process-group signal.
A separately reviewed generated-only Linux design may create the outer PID1 as
the host controller's direct child using an atomic clone3 PID descriptor, with
new user, mount and PID namespaces and no fallback if unsupported or denied.
The child must install the parent-death signal and check a held parent descriptor
before allowing any descendant or product execution. The host maps only the
calling UID/GID, holds the init descriptor through every path, verifies exact
identity and namespace, and waits actual init exit after timeout or termination.
Handshake EOF, parent death, map error, missing private proc or identity mismatch
must refuse before product execution. Retain both outer ECHILD gates, all SI-10
proof gates and existing source/host restrictions. Atomically binding PID1
alone does not prove descendant teardown; separate held-child, reparenting,
parent-death and partial-start native controls and exact review remain required.
