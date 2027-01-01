# SPEC-2756 · Default operator and native workspace journey

## D1 · User-visible outcome

Normal default CLI and attached TUI acquisition and native Core startup must
work in either order, including restart and offline cache reuse, under the same
selected workspace. This is the #2756 behavior, not merely a refusal to create a
conflicting legacy cache. Preserve workspace and service-data identity, every
existing cache byte, explicit selection and fresh-binding precedence, and
separate-root journeys. Do not silently move, delete, overwrite, recover,
relabel or adopt existing user data, weaken native isolation, or infer authority
from a cache name or receipt.

## D2 · Fresh and existing inputs

For a genuinely new default workspace, define one coordinated first-use layout
that both native and operator paths can create or discover regardless of which
arrives first. Existing native roots without an operator cache, existing valid
historical operator caches, explicit fresh bindings, unrelated entries,
incomplete roots and redirected/tampered inputs need distinct reviewed outcomes.
An existing valid historical cache remains at its original location; no existing
root or cache may be migrated or adopted implicitly. Any new binding, sidecar
or cache placement requires proof that it neither reinterprets existing data
nor weakens physical ownership, no-follow, image and execution custody. Unknown
or uncertain states refuse before mutation.

Draft #2772 explicit fresh initialization is a candidate input, not proof of the
default journey: it currently initializes only an absent workspace under a
private parent, is Linux-specific, requires an explicit command, and does not
solve stopped unbound or existing historical layouts. Preserve that branch and
its original Windows and dispatcher-skew limitations.

## D3 · Admission and publication

The #2804 shared-claim, read-only classification, root identity, absent/empty
semantics, staging interruption and owner handoff requirements apply to every
participating path. Both native launcher and direct gateway must be accounted
for, as must first client acquisition. A proposed atomic staged publication is
not product authority until canonical root-bound construction, private staging
and orphan disposition, no-replace/physical custody, crash behavior, host
support and launcher-to-gateway handoff have distinct architectural review and
native evidence. Unsupported or unproven host behavior refuses without an
unlocked fallback. Nonparticipating old dispatchers remain outside a new
cooperative guarantee; preserve the observed skew and do not claim rollback.

## D4 · Required end-to-end proof

Use actual exact-source installed Rust CLI and attached-terminal TUI, pinned
catalog archives and extracted images, native Core, REST and MCP on applicable
Linux and Windows x64/ARM64 hosts. Exercise client-first and runtime-first,
new and valid existing inputs, stopped/live restart and retained-supervisor
resume after verified prior-tree exit, cache reuse, rejected
tampering, unrelated entries, identity changes and forced first-use races.
Prove resulting workspace/service identity and preserved data before/after;
record host/artifact provenance and separate unavailable observations. Existing
#2554/#2561/#2563 routes and all prior failures remain distinct. Unit or
synthetic controls do not substitute for this installed journey. No release,
publication, deployment or promotion authority follows.

## D5 · Current implementation gate

Before user-facing admission or default-journey wiring, a concrete design must resolve supported input
classification, native/client winner protocol, root-bound canonical layout,
existing-cache and new-cache custody, interruption/orphan disposition,
cross-host/cross-session behavior and launcher/direct-gateway handoff, with
distinct architecture review. Work may continue on reviewed test-only
prerequisites without claiming default journey completion.


## D6 · Unwired read-only native-marker observation

A separately reviewed state-crate prerequisite may expose a read-only,
non-authoritative observation of the existing native-marker refusal baseline.
Use existing owner-validated no-follow root traversal, reject unavailable or
zero identity, bind held/named root and ordinary namespace identities before
and after fixed marker-presence checks, and return unavailable on errors or
changes. Marker contents are not parsed; no lock, file, cache, recovery or
cleanup is created. A negative observation does not establish legacy validity,
exclude concurrent changes, authorize mutation, or replace the #2804 shared
claim. It must have no product admission caller until D3/D5 are satisfied.
Generated no-write tests and real per-host semantics remain required; exact API,
implementation and evidence receive distinct review before delivery.

## D7 · Candidate sibling operator storage

A new operator cache may be provisioned as a private sibling outside the
reserved native workspace, physically bound to the selected workspace without
changing the workspace path or native identity. This is a candidate, not
permission to move, import, overwrite or reinterpret an existing cache. An
existing explicit fresh binding retains precedence. A valid historical in-root
cache remains at its original location and needs a separately reviewed
coexistence outcome; unknown, redirected, invalid, partial or unrelated entries
inside the selected workspace or reserved cache/binding namespace refuse without
mutation rather than being adopted or cleaned. Ordinary project files elsewhere
in the workspace's parent are not classified as workspace contents and must not
by themselves prevent the default journey; mutable-parent custody remains a
separate unresolved proof obligation.

The design must support ordinary default working directories without changing
parent permissions or granting additional authority. Where the parent is not
private, specify and prove the new sibling's initial private security, held and
named parent/root/cache identities, binding anchored in trusted workspace
state, and refusal when another principal replaces or redirects a name. A
private child alone does not prove custody of a mutable parent. Handle absence,
existing native root without cache, client-first and native-first races,
interrupted publication, duplicate/conflicting bindings, and launcher/direct
gateway handoff under the reviewed #2804 protocol. Do not treat an unproven
cross-session lock or incomplete stage as success. Exact location, binding,
platform semantics and historical/nonempty-root handling require independent
architecture review before user-facing wiring or publication.


## D8 · Single root-side publication candidate

Evaluate one owner-coordinated root-side commit as the sole authority for a
new sibling cache. Before that commit, a newly created private sibling is
unreferenced and inert: discovery must never scan for, infer, adopt, delete or
execute it. Interruption before publication preserves it without granting
authority; interruption after publication requires the committed binding and
all held/named identity and security checks to agree before use. A missing,
duplicate, partial, uncertain or replaced binding or sibling refuses without
mutating existing contents. Ordinary parent contents and existing cache bodies
remain unchanged. The design must define bounded orphan disposition without
implicit deletion or later adoption, and prove storage exhaustion behavior.

The current native workspace ID derives from filesystem identity and is not
by itself a durable generation identity. A transient owner locator likewise is
not a persistent workspace identity. For a live or stopped existing native root,
a binding must instead be established by a separately reviewed native-owner
operation under its actual lease and state protocol, or refuse until such an
operation is available. Do not infer authority from physical IDs, a sibling
receipt, a cache name, or a nonauthoritative marker observation. The operation
must preserve existing documents and service data, serialize competing writers,
bind the exact root and sibling, and specify recovery at every publication
phase. A first-use path needs equivalent coordination across client, launcher
and direct gateway; a completed cache alone is not a commit.

Before implementation or wiring, independently review the exact record and
commit protocol, prior-reader behavior and reader fencing, version/skew
compatibility, physical custody in mutable parents, durable publication and
interruption, stale records and identity reuse, cross-session claim and owner
handoff. Generated controls must establish pre-commit inertness, the single
commit, post-commit identity, replacement refusal, preserved existing bytes
and both winner orders on each supported host. An owner operation, record
location, crash recovery mechanism, orphan cleanup, or historical-cache
coexistence is not authorized merely by this candidate.


## D9 · Candidate owner transition and generated controls

For the D8 candidate, generate the binding nonce before preparing the sibling,
bind it to both proposed sides, and verify the same value while holding the
root owner lease and applicable shared claim immediately before committing.
A candidate owner operation may commit one versioned binding within the native
state journal only after exact input and authority validation; it must not
create an unreferenced cache itself or discover one by scanning. The published
native state head is the candidate authority transition, subject to verified
platform durability and prior-reader behavior. A failed or uncertain commit
returns unavailable and never treats a sibling as authoritative by inference.
Live callers require a separately authorized owner-mediated operation; a
stopped root requires legitimate owner acquisition. No existing owner, lease,
client authority or recovery behavior is bypassed. This section permits only
reviewed generated controls of the candidate transition and does not authorize
user-facing wiring or mutation of existing workspaces.

Controls must cover same-value binding, mismatched or absent nonce and
identity, generation conflicts, pre-publication and post-publication crash
phases, repeated calls, conflicting bindings, retained unrelated native
documents, and no authority from an unreferenced sibling. Retain the generic
journal tests and independently observe historical readers. Validate source,
process and fixture custody, and do not extrapolate synthetic control results
to the installed CLI/TUI, orphan cleanup, cross-session handoff or rollback.
Exact document schema, idempotence and previous-reader disposition require
independent review before code or native trials.


## D10 · Generated owner-precondition control

A reviewed test-only control may use a closed synthetic document containing
a fixed schema label, generated pairing value, and generated root/sibling
identity labels. It is not a product binding schema and grants no authority.
The generated controller must refuse mismatched proposed/prepared labels,
existing binding, stale generation, and unavailable identities before commit;
it must use the existing native lease and journal unchanged. Exercise ordinary
and explicitly fenced variants separately without choosing a product reader
floor. Preserve unrelated native documents and verify no authority follows
from an unreferenced sibling. No existing cache, real workspace or owner is
touched. Exact test source, fixture custody and controls require independent
review before execution. The separate historical-reader phase study is not
replaced. The production owner operation and physical security implementation
remain subject to a separately reviewed exact design.


## D11 · Owner startup and live-operation contract

The normal client, launcher and direct gateway must participate in the same
reviewed first-use protocol without changing the selected workspace or
services roots. The services manifests define pinned client releases; they do
not alone authorize a client image. A separately installed client connecting
directly is not proof of ordinary launcher acquisition or offline reuse. Keep
owner/workspace identity distinct from the verified role-specific client and
cache image identities.

For a live native root, the existing owner retains the lease and any new cache
binding requires a narrowly typed, authenticated, owner-mediated operation
with reviewed role checks and held capability transport. A caller-supplied
path, nonce, receipt or physical identity is not authority. For stopped and
new roots, define actual owner startup, shared claim, first-client sequencing
and direct-gateway participation before any client cache mutation. If these
preconditions cannot be established, refuse without modifying existing data.
Do not expand existing observer, admin or MCP permissions implicitly.

Historical dispatchers that do not participate in the new protocol cannot be
made cooperative by the native reader fence alone. Preserve the observed
legacy lock and older-reader results; do not claim mixed-version safety,
automatically roll back, or delete/reinterpret a foreign cache or lock. Define
explicit supported refusal and recovery behavior. A valid historical in-root
cache remains separately governed and unchanged.

Exact caller authentication, operation schema, capability handoff, owner
startup and crash recovery, cross-session/platform support, nonparticipant
boundary, and existing-cache coexistence require distinct review and real-host
proof before product wiring. Direct client invocation and synthetic document
retention do not qualify the requested default journey.


## D12 · Generated real-owner lifecycle slice

A separately reviewed generated-only control may exercise the existing actual
launcher and direct gateway against fresh private scratch workspaces and
services, in each supported baseline order: absent root for launcher and
existing empty root for direct gateway. Also test a separately generated
initialized no-document root with the launcher; do not conflate it with an
existing empty directory. Observe the real native lease while
the owner is live, a competing owner refusal, complete owned-process exit and
lease release, then a new owner on the same root and retained generated state.
Use exact source-built or pinned images, isolated scratch and bounded owned
process custody; preserve failures and do not touch live instances. Invalid
launcher-empty and gateway-absent cases retain their existing refusal semantics.

This is a baseline lifecycle slice, not a shared first-use claim, cache
admission, owner operation, old-dispatcher coordination or default CLI/TUI
proof. A lease observed after startup does not serialize pre-start mutation by
nonparticipants. Exact fixture, process-tree cleanup, image/source binding,
negative controls and host scope require independent review before execution.
Observe actual child ancestry and separate owner refusal stage from occupancy
and missing service-manifest failures.


## D12 evidence · Generated Linux owner baseline

On generated isolated Linux x64 roots with source-bound Core `422a0623`, the
launcher with absent root, direct gateway with pre-existing empty root, and
launcher with initialized no-document root each reached ready twice. During
each owner lifetime an independent native lease contender refused with the
lease-held result. The observed owner images exited, the private PID namespace
was empty, and the same root and generated state survived restart. No custodian was observed in the
ready-time process roster. Launcher/empty and gateway/absent returned
nonzero without changing their root shape; their precise refusal stage was
unavailable. Receipt SHA-256 is
`0a29d7153d9fc2fc3d6bab00f57a67d2d932c0568f657751be60be2c9a1ed589`.
Earlier identity and roster attempts remain separate failed evidence. This
observes the existing post-start native lease, not a pre-start shared claim,
operator admission, old-dispatcher safety or the default client journey.


## D13 · Unwired shared-claim prerequisite

A separately reviewed state-crate prerequisite may prepare a nonauthoritative,
unwired first-use claim API over an already held, validated directory identity.
It must not select a workspace, create a lock file, admit a client, initialize
state, modify cache data or be called by product paths. Unsupported hosts or
unverified semantics refuse without fallback. The caller's held/named root
identity and physical security must be revalidated at acquisition and release;
unknown identity and contention are not success. Exact ownership, recursion,
deadlines, handoff and failure semantics require review before implementation.

Linux directory-handle controls and Windows mutex mechanics are generated
observations, not proof of cross-session operation, existing-object security,
launcher-to-gateway transfer, abandoned-state recovery or old-dispatcher
participation. Windows must remain unavailable until those gates are met; a
Linux-only prerequisite does not qualify the default journey. Generated tests
must cover independent process contention, release, identity changes and
no persistent root entry, with platform-appropriate custody. Product wiring
requires the full D3/D5/D8/D11 contract and separate exact review.


## D13 evidence · Unwired Linux claim

A generated isolated Linux x64 control exercised the unwired held-directory
claim with independent open descriptions and processes. It observed exact
WouldBlock contention, ordinary release and reacquisition, killed-holder
reacquisition, and UnsafePath on a replaced named root; both generated original
and replacement directories remained empty. The exact reviewed test output
SHA-256 is `f9dfbb28c18b62fc2c83e025e3fa1683c2f160b7260ecd626293c9bd0404983c`.
A prior generated attempt failed and remains separate evidence. Linux library
and test Clippy and a Windows GNU cross-target library Clippy passed; this is
not a native Windows claim. No product entry point uses the primitive. The
pre-start owner handoff, cross-session/platform semantics, historical
nonparticipants and installed CLI/TUI journey remain unproven.


## D14 · Generated mutable-parent coordination observation

A separately reviewed generated-only Linux control may take an advisory lock
on a held, caller-owned parent deliberately configured group-writable, without
creating or changing a file or child name. Compare two distinct absent sibling
workspace names under that same parent using independently opened directory
descriptions and independent processes. Observe exact busy/release behavior,
no creation under either name, and unchanged parent identity/security and
contents. Retain generated fixtures and explicitly record cross-workspace
serialization as interference. Use bounded child cleanup and isolated scratch;
unknown results remain unavailable. Exact test, custody and wrapper require
distinct pre-execution review.

The parent lock is coordination only; it does not weaken existing root or
cache ownership, authorize workspace data, exclude nonparticipating writers,
or establish safe behavior if the parent or an ancestor can be replaced. It
is not a product claim or permission change and does not provide Windows,
per-workspace isolation, owner handoff or default journey qualification.


## D14 evidence · Shared-parent interference

On a generated isolated Linux x64 parent owned by the caller with mode 0775,
independent attempts for two distinct absent workspace names each observed
WouldBlock while the same parent directory was locked; both acquired after
release. The held/named parent identity, selected owner/mode/timestamp metadata
and empty contents matched at both endpoints. The reviewed test stdout SHA-256
is `f7f35b3940d7e83e165db52beb61594d3d219e43ae5ec8b8fe5bbc77723c74d7`.
This shows cross-workspace advisory interference under the generated exclusive
runner premise. It does not establish authority, transient mutation exclusion,
per-workspace isolation, Windows behavior or default-journey qualification.


## D15 · Generated per-workspace runtime-claim candidate

A separately reviewed generated-only Linux control may evaluate two private
coordination objects addressed by a bounded versioned encoding of held parent
identity and exact final component. A digest may index an object only if the
full encoded key is retained and compared exactly, with collision/mismatch
refusal. No caller-selected digest grants authority. Use an exclusively created
private generated runtime namespace and generated records; no real user runtime
directory, workspace or existing object may be touched. Observe that same key
contends, distinct names under one parent can hold concurrently, and a killed
holder releases its kernel lock without deleting or changing the coordination
object. Verify held/named identities, file type, owner, permissions, link count,
exact bytes, no workspace creation and unchanged unrelated entries.

This control does not establish trusted discovery or provenance of a real OS
runtime namespace, coherent mount identity, atomic initialization, absence of
cleanup-induced split locks, historical dispatcher participation, Windows or
owner/client handoff. Unknown/pre-existing data and unsupported hosts remain
fail-closed. Exact code, bounded child cleanup and isolated wrapper require
independent review before execution; old-dispatcher compatibility is a separate
actual-binary observation, not inferred from this generated control.


## D15 evidence · Generated per-workspace coordination

In one isolated generated Linux x64 namespace, a same-parent/same-name attempt
observed WouldBlock while a different name under the same parent acquired its
separate coordination object concurrently. Killing that second holder allowed
reacquisition without deleting either object. A simulated same-index wrong
record was refused; object identity/selected metadata and bytes, an unrelated
file and the absent workspace entries were unchanged at the measured endpoints.
The reviewed test stdout SHA-256 is
`49525a2345ce5fbb89a0f4a46e011baa6e742d87a989785aa94050e1a6036a3e`.
This synthetic test does not establish atomic namespace/object publication, a
real OS runtime directory, cleanup/split-lock resistance, old-dispatcher
cooperation, Windows, owner handoff or the installed default journey.


## D16 · Generated nonparticipating dispatcher observation

A separately reviewed Linux control may invoke an exact source-bound earlier
dispatcher against an exclusively generated, initialized scratch workspace
while a distinct process holds the D15-style synthetic per-workspace lock.
Use checked service definitions, no external network or live owner, bounded
process/namespace custody and no existing user data. Independently verify the
synthetic lock is held before and after each invocation, and record closed
result and generated workspace/cache changes for CLI and TUI separately. Do
not assume either mutation or refusal. Retain all generated fixtures and fail
unavailable on uncertain source, process, lock or cleanup.

This observes earlier executable behavior only. The synthetic lock has no
production authority, and an old executable is not required to understand
it. No automatic rollback, cleanup, migration, installed qualification or
mixed-version cooperation follows. Exact binary/manifest provenance, bounded
output and fixture/process isolation require distinct pre-execution review.

Generated Linux x64 observation `prior-002` exited successfully at the
controller and recorded nonzero earlier CLI and TUI exits, changed generated
workspace snapshots, and an existing cache directory containing no entries
other than zero-byte `.lock` files. The synthetic claim remained unavailable
to an independent lock attempt before and after each dispatcher. The receipt
does not count entries, identify the cause of either nonzero exit, establish
old-dispatcher participation, or prove any product handoff. The earlier
`prior-001` stopped before fixture execution because two pinned support-module
mounts were missing; retain that failed setup separately. Exact fixture and
receipt require independent verification.

## D17 · Generated Windows marker fixture custody

The exact fcee1328 Windows ARM64 job 164549747131 failed the D6 generated
marker test with `Owner`; the failing case and cause were not reported. Retain
that result. A separately reviewed test-only follow-up may create its fixture
children below a freshly generated private parent made by the existing native
workspace creator. Native owner and no-follow validation remains unchanged.
Verify the generated children's actual owner acceptance and held/named identity
on the host; do not assume inherited access-control behavior. Fixed case-stage
observations may locate a failure without disclosing paths or raw security data.
The exact fixture, source and host workflow require distinct review before a
separate generated-only native observation. An unavailable or failed result
does not establish host support, product admission or the default journey.

The separate cd5222ce ARM64 job 164559356648 created the private parent and
passed the absent case, then the ordinary empty child failed `Owner`. This does
not distinguish the child's owner from its DACL. Preserve that result; private
parent creation alone did not make this fixture acceptable on that runner.

## D18 · Explicit generated Windows child fixture

A separately reviewed test-only fixture may create fresh child directories with
an explicit descriptor derived from its already verified and held generated
private parent, rather than relying on inherited ownership or DACL behavior.
The existing native owner/no-follow/identity checks remain unchanged and must
validate each child on the actual host. Refuse any unavailable descriptor,
creation, identity or owner check; never adopt an existing path or change
permissions on an existing object. Preserve D17 failures and report fixed case
stages only. Exact Windows API use, generated parent custody, cleanup and host
workflow require distinct pre-execution review. This is a test fixture, not
production admission, host qualification or permission to alter user data.

## D19 · Workspace-independent selected operator cache

For fresh and native roots, evaluate a user-private operator cache outside the
reserved workspace, keyed by the full pinned client release selection rather
than workspace identity. It is an acquisition cache only, never workspace or
service authority. Participating clients must not create the workspace or an
operator cache/lock inside it as a prerequisite for acquiring a client. Keep
historical valid legacy cache precedence under a separately proven classifier;
preserve all old cache bodies and refuse unknown or unsafe existing state.
Earlier nonparticipating dispatchers remain a distinct unresolved limitation.

Specify and verify normal per-platform cache-root selection (including unset,
relative, redirected, unowned and unavailable inputs), held namespace and
same-selection publication, split-lock/cleanup behavior and exact byte/image
custody before implementation. #2772's already selected fresh-cache precedence,
archive and manifest verification, sealed image execution and failure boundaries
must not be weakened; a new cache location cannot convert its unproven Windows,
host or release scope into evidence. Cache reuse must revalidate the selected
bytes and offline misses must not create a cache or workspace. Fail closed on
unsupported or uncertain custody, while delivering the normal journey on each
host whose full contract is proven.

Prove empty/offline behavior, online acquisition and network-absent reuse,
distinct pins and concurrent same/different selections, client-first followed
by native launch, native-first followed by verified whole-owner-tree exit and
reopen, unchanged historical cache data, both CLI and attached TUI, service/data
identity and retained-supervisor resume. Preserve all original failures. Exact
platform layout, classifier, code and native controls require distinct review
before wiring or claiming the journey works.

## D20 · Live marker observation without reading the lease file

The e3f4439e Windows ARM64 job 164562664801 reached the native case after the
private parent, empty and legacy cases, then failed with OS error 33. That case
snapshots file bytes while a native lease is live, so the failure does not show
whether the subsequent marker observation was reached. Preserve the result.

A separately reviewed generated test may observe marker presence and held/named
root identity while the owner lease is live without reading the locked lease
file. After verified owner close, retain the full before/after byte and metadata
comparison for the marker observation. Do not claim full live-tree byte equality
from the live check. Native validation, case stages and all owner checks remain
unchanged. Exact source and host workflow require distinct pre-execution review.

The separate 78bbe2f8 Windows ARM64 job 164564563836 passed the generated
test, including private-parent, empty, legacy, native-live, native-closed,
three marker and partial stages. The live observation checked marker and
held/named root identity without reading locked lease bytes; the closed-owner
case retained the full snapshot comparison. The earlier `Owner` and OS-33
failures remain distinct. This does not qualify the default client journey,
concurrent writers, Windows execution custody or any other host.

## D21 · Unwired selected-archive verification prerequisite

A separately reviewed catalog-only slice may introduce the bounded pure
selected-operator archive verifier from exact #2772 draft 226da3ae and extract
its shared selection validation without changing existing Installer behavior.
It may expose verified archive bytes as a prerequisite, but has no launcher
caller, cache layout, network acquisition, executable authority or default
journey claim. Preserve exact role/host/pin, archive and executable checks and
all existing negative controls. Verify existing Installer behavior and the
copied source/test equivalence; review exact code and focused results before
delivery. This does not transfer #2772 ownership or resolve its pending gates.

## D22 · Unwired selected-cache key prerequisite

A separately reviewed, pure catalog helper may encode the validated complete
operator selection in a bounded, versioned canonical record and derive a
lookup digest. The full record remains necessary for collision refusal; the
digest alone is never authority. Distinct roles, hosts and pins must remain
distinct and invalid or oversized selections refuse. The helper performs no
filesystem, network, lock, cache or launch action, and has no default caller
until D19 layout/custody and #2772-compatible execution are proven. Exact
encoding, collision behavior and focused controls require distinct review.

An independent generated Linux check at ea8cae4f re-encoded four exact
legacy/current CLI and TUI selections and matched all four keys, with twelve
cross-selection mismatches. It did not test held slot admission, collision
handling, host execution or the default journey.

## D23 · Unwired held operator-cache prerequisite

A separately reviewed Linux catalog slice may introduce the exact held-cache
implementation and generated controls from #2772 draft 226da3ae, using D21's
already reviewed archive verifier. It has no launcher/default-layout caller and
must retain existing closed scanning, archive/manifest verification, held lock
and failure semantics. It does not adopt a user path, prove selected-slot
publication, release a lock early, or authorize execution. Verify exact source
equivalence, focused cache controls and existing Installer regressions. Any
early lock release and sealed-image handoff is a separate design and proof;
this prerequisite does not transfer #2772 ownership or qualify any host.

## D24 · Unwired explicit held-cache release

To support a future sealed-image handoff without holding a cache lock for the
lifetime of an attached TUI, a separately reviewed Linux cache API may consume
its held cache and explicitly report verification/unlock failure. It must not
itself launch an image, weaken cache checks, remove a lock file, adopt a slot or
install a caller. A failed release cannot authorize launch, even if closing the
handle subsequently releases the OS lock. Generated controls must distinguish
contention, successful release/reacquisition and refusal after cache corruption.
The sealed image, post-release custody and equivalence to #2772's held-through-
launch behavior remain separate pre-wiring obligations.

## D25 · Unwired held selected-slot admission

A separately reviewed Linux catalog prerequisite may inspect an already-held,
caller-authorized private namespace for an existing selected bundle without
creating files or directories. It must compare the complete D22 record, retain
and revalidate bundle/cache identities, refuse unknown entries, redirects,
malformed or colliding records and acquire only the existing D23 cache lock.
Absent slot must return absence without creating a namespace, slot or lock.
The caller's namespace authority, named ancestry and platform-root selection
are not established by this helper. No launcher caller, staging/publication,
sealed execution or default journey follows. Exact held-file/record custody,
offline no-write, collisions, concurrency and failure controls require review.

## D26 · Closed final-bundle recovery candidate

An uncertain current publication result must fail without launching or
claiming completion. A later owner may treat a visible final bundle as candidate
cache data only after independently re-establishing held namespace and slot
identity, exact full selection, closed recognized structure and the existing
cooperative lock; any selected archive and eventual executable must still pass
all independent verification. Before use, the later owner must successfully
sync the held recognized bundle and namespace itself; this does not establish
whether the earlier owner's sync succeeded. This does not prove that an earlier publication
completed, confer workspace/service authority, or permit adoption, deletion or
repair of unknown or staging objects. A partial/ambiguous structure, collision,
replacement, split-lock risk or failed current sync refuses. Exact publication,
crash boundaries and observed recovery require distinct review and controls
before code or wiring; old dispatchers remain nonparticipants.

## D27 · Generated held-bundle publication controls

A separately reviewed Linux generated-only control may exercise the concrete
D19/D26 bundle publication with the D22 full record and D23 held cache, under
an exclusively generated private namespace. Preserve no-replace semantics,
held identities, no automatic orphan adoption/deletion and closed outcomes.
Exercise complete publication and existing-final collision, independent
contenders, interruption before and after rename, injected sync/identity
failures and unsupported no-replace without claiming during-syscall atomicity
or universal durability. Uncertain child or namespace cleanup remains
unavailable. The exact fixture, capability transport, process custody and
source-bound runner require distinct review before execution. This control is
not product wiring or host qualification.

The separate Linux x64 generated `slotpub-002` runner passed its two selected
controls: prepublication and post-rename-return child interruption, two
contenders with one no-replace winner, held identity/record checks and
independently reopened final data; plus simulated sync/unsupported-operation
and identity failures. It does not prove interruption during rename, actual
sync failure behavior or general durability. `slotpub-001` passed its first
control but its wrapper rejected the libtest summary before the second; retain
that parser failure and fixture separately.

## D28 · Unwired held selected-slot publication

A separately reviewed Linux catalog operation may create a selected bundle
only under an already held, caller-authorized private namespace. Refuse
offline creation before any write. Use bounded unpredictable exclusive stage
names, the full D22 record, the existing held D23 cache lock, no-follow
held/named identity checks, synced record/cache/bundle and same-parent
`renameat2(RENAME_NOREPLACE)`. Existing final, unsupported operation,
collision, changed identity, failed sync or uncertain result refuses without
deleting or adopting any stage or existing object. Revalidate and sync final
identity before returning a held slot. Later recovery is limited to D26; no
prior completion, namespace authority, sealed execution or launcher behavior
is implied. Exact code, collision/interruption/failure tests and independent
review are required before any default wiring.

## D29 · Unwired synchronized slot recovery

A separately reviewed Linux catalog API may consume an observed held selected
slot, verify it, sync its held selection record, cache directory, bundle and
namespace, then reverify before returning a distinct recovered-slot type. A
failed or unavailable sync, changed identity, invalid record or lost lock
returns no recovered type and cannot authorize use. Sync of these objects does
not prove prior completion or durability of nested archive bytes. The type may
not itself launch or expose cache use until separately reviewed composition;
offline absence remains no-create. Generated success, replacement and injected
sync-failure controls are required. Namespace ancestry, sealed-image handoff,
old dispatchers and default journey remain separate gates.

## D30 · Unwired Linux cache-base selection

A separately reviewed pure Linux helper may select a nonauthoritative cache
base from explicit environment values. Follow the XDG Base Directory 0.8
convention: use a nonempty absolute XDG_CACHE_HOME; otherwise use an absolute
HOME/.cache for unset, empty or relative XDG. Refuse missing or relative HOME
for fallback, parent traversal and unsupported path components. Security
failure after selecting an absolute base must not fall back elsewhere. Preserve
valid Unix non-UTF-8 paths. The helper performs no filesystem/network I/O and
does not authorize opening or creating a path. Held ancestry, ownership/ACL,
first creation, other platforms and launcher use remain separately reviewed
gates. Exercise priority, fallback, invalid and non-UTF-8 inputs.
