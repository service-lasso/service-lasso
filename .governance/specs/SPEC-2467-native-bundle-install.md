# SPEC-2467 · Verified native Core bundle installation

Active Development under #2467, #2383 and #2379. Generated qualification first;
no publisher changes, production trust mutation, external default promotion or
live user workspace transition. Native operation requires no Node or Go.

## B1 · Distinct release identity under existing Core trust

The existing `lasso_updater::Release` admits only `service-lasso-core-api` and a
single `lasso-api-{host}` image. That signature can never authorize a bundle.
Add a separate closed bundle release payload with an explicit schema/product
identity, same Core repository/channel/key/revocation authority, sequence,
issued/expiry policy, version, exact source revision, host/target/triple, canonical
archive name/URL, byte size, SHA-256, component-manifest SHA-256 and complete
extracted file inventory. Reject single-image envelopes, unknown/duplicate fields,
wrong product/channel/host/source/inventory and invalid signature before creating
or changing an installation. Existing API release parsing remains unchanged.
Never add product keys, accept a runtime public-key override or reuse operator
client catalog authority. Generated qualification may supply an ephemeral Trust
to an explicitly named fixture verifier; it cannot grant production admission.

## B2 · Private exact archive admission

The current product archive has exactly launcher, gateway, API worker, process
custodian, component manifest and provenance at fixed sibling names. Bind all
six exact file digests through the signed bundle identity. Admit only the reviewed
closed archive format, regular files, bounded sizes/count, expected native images
and matching metadata. Reject traversal, aliases, hard/symbolic links, reparse
ancestors, duplicates, extra entries, malformed/trailing archive data and target
mismatch. Extraction is private; verify copied bytes and directory/name identity
before any candidate execution. Held file/namespace checks preserve the existing
launcher continuity model; document the same-UID trusted-writer limitation.

## B3 · Installation custody and explicit selection

Use a dedicated private installation root outside services/workspace authority,
under existing Core release ownership and pre-enrolled policy. Existing API-only
installation/enrollment never implies bundle opt-in. Maintain independent
monotonic sequence/equivocation protection for bundle identity; API-image
sequence state is neither reset nor borrowed. Do not write user workspaces,
package-manager paths or foreign command names. Retain the original versioned verified archives in that root; materialize each
selected bundle into a fresh private held directory before launch. A closed
journal record binds archive, materialized directory identity, candidate/prior
identities and transition state. Serialize installers with an actual retained installation
lease. Atomically select only a completely verified admitted bundle. Interrupted
or uncertain activation never implies readiness or permits a blind retry.
Reopen validates journal and all selected/prior bytes before use. Preserve the
verified prior selection on acquisition, validation, trial or activation failure.
Read-only/offline selection rechecks the original signed evidence, archive and
extracted payload. A materialized directory lifetime covers all direct
descendants, policy restarts and service handoff. Direct installer/launcher exit
alone never authorizes its deletion. Persist uncertain launch custody and retain
files until the existing native owner proves the captured bound runtime fully
stopped; foreign, live or unknown bindings cannot authorize retirement. Explicit
no-effect informational trials and OS spawn failures require separate evidence.
No PATH search, language-runtime fallback or catalog discovery.
CLI/TUI remain on-demand catalog-only acquisitions, outside the Core bundle.

## B4 · Command ownership and production boundary

First implement and prove the bundle owner in generated isolated installation
fixtures. Coordinate the canonical installer adapter and its pre-enrolled trust
source with the coordinator before admitting product CLI flags. Explicit native
selection must not overwrite/adopt a foreign launcher, infer migration consent,
change publisher defaults or activate a production channel. Existing single-image
updater and package-managed policy remain separate and intact. Any future external
default promotion or live trust enrollment requires release-owner authorization.

## B5 · Actual proof and delivery

Use exact clean product archives, two versions and the actual installed native
launcher/gateway/API/custodian with empty PATH. Cover cold, warm/offline, repeated
selection, failed replacement and prior reuse; invalid signature/product/host,
archive/payload substitution, unknown inventory, foreign/redirected destinations,
concurrent installers and interruption at every durable transition. Verify normal,
error and signal cleanup and fail closed when teardown is unconfirmed. Kill or
exit installer and launcher independently while descendants remain, assert files
retained across reopen, then confirm actual bound shutdown before owned cleanup. Record
source, signed release, archive, extracted identities, command selection and actual
lifecycle effects distinctly. Keep historical/current reader compatibility honest;
never imply an older API-only reader can consume the bundle journal. Require each
supported host lane before claiming cross-platform installed qualification.
Distinct exact-head review, signed immediate pushes, required checks, normal
develop merge, actual postmerge proof and clean owned worktree disposition apply.

## Generated Linux archive observation

The pure archive owner admitted the exact #2383 product archive from source
`c1206cbb75ac3e9346178aa249a169a6b04fdc7a`, version
`0.1.0-dev.c1206cb`, SHA-256
`9ae9f477fe529ee4a1ba6511a13f97d5a8f24f138450ff1ae7218d7911c30904`.
A separately named example generates an ephemeral qualification signer and binds
the supplied expected source/version; it never loads a production key or grants
product enrollment. Thirty trials cover the positive archive plus trailing gzip,
archive/header/link/padding/duplicate/inventory/digest, metadata relationship and
foreign native-image refusals, including re-signed altered fixture identities.
This proves archive admission only: no installed selection, rollback, live
migration, host other than Linux x64 or production admission is inferred.

## Generated archive custody observation

The same exact c1206cb product archive passed descriptor-relative private original
archive staging, mandatory post-copy admission and warm/offline reopen readback.
Nineteen generated Linux cases kill the actual Rust staging process at intent,
creation, inode custody, verified copy, reservation, publication and unlink phases.
Known byte publication recovers without runtime replay. Creation without durable
inode custody, incomplete copies and unknown same-inode bytes refuse and retain
the file. Non-publication recovery may delete only after full signed expected
archive bytes and durable identity revalidate; all owned-table records validate
before cleanup. Replaced incoming/destination
inodes, same-identity modifications, inconsistent ownership records and corrupted
retained archives refuse with unchanged journal and foreign
bytes preserved. This is archive custody only; runtime directory materialization,
all-descendant lifetime, actual selection/rollback and other host execution remain
required. No command adapter, production trust/default or runtime effect is admitted
by these observations. Eight retained original archive slots bound this stage;
capacity refusal cannot delete an unknown slot or a verified prior selection.

## B3a · Optional descendant lifetime protocol

A private optional lifetime profile binds an exclusively created materialization
control directory, fixed lease-file identity, random slot nonce and signed release
fingerprint. It conveys no executable, credential, authentication, workspace or
selection authority. Each admitted canonical launcher, gateway, policy worker and
custodian holds the same shared lease before effects and throughout its process
lifetime; custodian handoff and worker restarts retain the original directory.
Absent profiles preserve existing behavior. Startup hooks run after the offline
`--inspect-journals` branch (and validation-only branches); those remain evidence
only and cannot become launch grants. Missing/stale/retired/redirected profiles
refuse before runtime effects. Native instance bindings may carry the optional
lifetime tag so the existing authenticated owner exchange can associate an actual
runtime with its recorded materialization; unguarded readers remain unqualified.

Retirement requires exact signed bytes and directory identity, the captured bound
stopped runtime, and exclusive lifetime lease. Publish a durable retired marker
under that lease before deleting known files, so a late child that has been
created but has not acquired its shared lease cannot begin effects. Unproven
launch custody remains retained. Test installer/launcher loss, stale profiles,
creation-to-acquisition interruption, policy restart, live service handoff and
retirement overlap. Every surviving descendant must either retain the lease or
be rejected before effects; process IDs and absent listeners are never proof.
This protocol does not admit new installer flags or production trust/defaults.

Installer-qualified runtime archives additionally compile all native members in
custody-required mode and attest that mode in signed provenance. Omitted child
propagation then refuses before effects. Ordinary source/standalone packaging
keeps optional mode; metadata alone never upgrades an older image. This is a
build-time switch with a Cargo rebuild trigger, never a runtime trust override.
Qualification must rebuild the same target without that input and prove the
ordinary optional default returns. Selection pins the lifetime profile release
fingerprint independently to the actual selected signed envelope. Private worker
handshakes must match the expected tag; omitted/mismatched propagation refuses.

B3a intermediate proof: actual gateway/policy worker hold the optional profile
through policy restart and gateway loss. An orphan policy worker prevents
retirement until it exits. Actual missing/mismatched policy-child propagation
refuses readiness. Required-mode gateway, policy worker and custodian reject
omitted profiles; rebuilding the same target without the build input restores
optional behavior. State tests and API/launcher strict all-target Clippy pass.
These are generated process tests, not installed selection, service handoff or
custodian retention proof; those remain outstanding before runtime qualification.

The clean b7936255 product archive (SHA256
5a858050a501fdb53ae8db37fd2abfaa2501a733e85eb9fe53394d8892a84ca6)
passes generated typed admission, retained original archive/offline reuse, and
actual required-mode canonical serve plus gateway/policy lifetime proofs. The
canonical fixture uses a fresh absent workspace under a private non-writable
ancestor chain, matching the existing launch contract. All members refuse an
omitted required profile before effects; policy-child omitted/mismatched profiles
also refuse readiness. This does not prove installed selection or live service
handoff, and the source-built archive remains productionAdmission=false.

B3a live service proof now starts an actual controlled service through the native
HTTP service owner and packaged custodian. The policy worker restarts while the
service remains owned. After gateway loss, independently held policy and custodian
pidfds prove that retirement remains refused first for both children, then for
the custodian alone after the policy worker exits; only custodian cleanup and exit
allow retirement. The external service records that the private custody profile
was not propagated into its sanitized environment. This is Linux generated
qualification; installed selection and physical Windows/macOS proof remain open.

B3b preparation creates a fresh private per-runtime directory from the retained
original archive only after current enrolled-key verification and protocol
qualification. Persist a nonce intent before directory creation, then directory
profile and each file identity before declaring preparation complete. Bind the
profile fingerprint independently to the signed release payload. Hold installation
lease, shared lifetime guard and extracted file handles; recheck all bytes and
names before use. Preparation is not selection or launch authority. Interrupted
or unknown materializations remain retained and block automatic reuse; do not
clean them on ordinary guard drop or infer ownership from a reused file identity.

B3b intermediate preparation proof passed 11 actual-archive process cases:
fresh copies across reopen; interruption at intent, directory, file identity,
copy and completion; modified, substituted, extra, missing-lifetime and replaced
directory refusals with exact bytes/inodes retained. Live guards refuse exclusive
retirement, ordinary drop preserves the directory, and retained original bytes
are reverified before each fresh materialization. Older non-qualified archives
refuse materialization. Full updater tests and strict all-target Clippy pass.
An additional same-inode lifetime-marker substitution case is being run against
this candidate. No prepared directory is automatically adopted for execution.

The exact 12-case preparation rerun passed, including same-inode lifetime-marker
substitution. Before any execution, live held/named reads and prior-record reopen
now enforce exactly 0500 for each signed native-image member and 0400 for each
metadata member, including refusal of special bits. The expanded process proof
adds twelve live role/special-mode changes across all six members and three
chmod-only reopen cases. All six consuming lockfiles now pass full locked Cargo
metadata resolution; the earlier --no-deps observation was insufficient for the
standalone Core lock and has been replaced with the complete graph check.

All fifteen expanded preparation cases passed, including twelve live chmod
refusals and three chmod-only reopen failures. Controlled canonical execution now
uses the retained original archive and `Materialization`'s internally bound
profile while installation lease and extracted handles stay held. It starts the
actual packaged canonical member with empty PATH, checks the native instance tag,
closes its owned input, waits for successful child exit, and reuses the existing
`native_bound_stopped` owner check. The generated fixture then proves exclusive
lifetime retirement after all holders have exited. It preserves the root on any
unconfirmed failure. Core is a fixture-only dev dependency for that existing stop
check; no duplicate authority or production updater dependency was introduced.
This is generated Linux canonical execution, not selected installation admission.

The controlled real listener now receives fresh per-launch random credentials,
uses explicit automatic port policy, and creates its catalog with private mode.
Readiness requires a complete newline-terminated frame of at most 8192 bytes,
a live owned child and an endpoint matching the captured instance. A focused
frame test refuses EOF fragments, oversized, empty and non-ready frames. Three
independent actual trials passed with randomized credentials and ephemeral ports.
The first stricter rerun had refused early EOF and retained its fixture; the
cause was not proven, and that failure is not reclassified as a successful run.

## B3c · Generated selection transaction

Selection is a durable archive reference in the explicitly enrolled installation
root; it is not runtime readiness or a workspace/reader migration permit. First
implement it only in generated fixtures, with no product CLI flags or ambient
trust discovery. Reverify current and prior selected original archives and their
signed identities before a replacement. New selection requires the exact fresh
highest observed offer and current policy; explicit rollback may name only the
stored verified prior selection under current authority/policy, never an arbitrary
lower sequence or a revoked signer. The observation floor never decreases.

Persist a pending transition before an informational candidate trial. The trial
runs only the held canonical member's fixed `--version` path, with no credentials,
empty PATH, bounded complete output, owned process handle and confirmed exit.
OS spawn refusal, verified informational failure, and uncertain child teardown
are distinct outcomes. Before committing, recheck candidate bytes, roles, profile
binding and original archives. Commit current and prior selection references
atomically only after successful trial; otherwise preserve the prior selection.
A pending transition after process death never implies readiness or authorizes
replay. Preserve its files and refuse automated selection until explicit evidence
can settle it; do not adopt a PID or infer success from an absent listener.

Persist selection-observed evidence in the bundle authority journal so removal
of the selection document cannot look like fresh enrollment. Old bundle-owner
readers must refuse the new journal rather than ignore that state. Native runtime
workspaces remain separate: a selected archive reference cannot substitute for
the remaining reader, captured owner, stopped checkpoint or lease evidence needed
for any runtime replacement. Generated two-version fixtures may explicitly use
the already reviewed canonical execution controller after selection and must
retain all productionAdmission/selection-authority limits in their receipts.

Custody audit found the gateway's early `--prepare-editor` write branch preceded
the runtime guard. It now acquires and holds the profile before preparation.
Ordinary optional mode remains unchanged; required mode refuses missing custody
before catalog/workspace creation. Offline journal inspection and validation-only
modes remain separate. The older b793/98f generated archives prove only their
exercised runtime entrypoints and are not claimed as complete write-path custody
qualification; fixed archives require the additional preparation refusal proof.

Installer-qualified version spelling uses the closed bundle identity grammar:
1–96 ASCII characters, leading digit, then letters, digits, dot, plus or hyphen.
The product builder refuses unsupported qualified versions before any build or
output creation; ordinary standalone build labels retain their existing scope.

B3c generated proof passed fourteen cases against the exact b793 and 98f runtime
archives, with five canonical executions: native v1/v2/v1 reuse on the same
captured stopped workspace, plus successful native prior use after informational
mismatch and OS spawn refusal. It covers unchanged floor 2 on rollback, repeated
selection, stale/expired offers, four interruption phases, missing selection
evidence, prior bundle-owner refusal, prior tampering before rollback and after
trial, post-trial expiry, concurrent-owner exclusion and pending-state refusal.
Synthetic rejected/spawn candidates are explicitly generated fault material, not
claimed clean product builds. Original input archive identities remain pinned.
Complete fixed-archive write-path custody and supported-host qualification remain
outstanding; archive-reference selection grants no runtime/reader adoption.

Fixed clean 5892 archives use distinct versions a/b. Archive a, SHA256
a7d4020a2fc7969f9e90570f0839fc33295307b08d2a1e42544e0dd358edfc03,
passed actual canonical/gateway/API/custodian lifetime and service-handoff proof,
including both editor preparation custody cases. The product qualification driver
now derives a generated release from the pinned closed archive, checks expected
native host before work, pins fixture digests, requires clean qualification
source and retains separate archive/staging/materialization/canonical/lifetime
receipts. Runtime test payloads come only from verified archive bytes in a private
home-rooted directory, retained on any failure. Hosted supported lanes and full
selection/reader/runtime authority remain separate gates.


## B3d · Captured runtime custody and owned retirement

Reuse the reviewed native owner socket implementation in Core without changing
its closed HTTP parser, fresh possession proof, same-socket credential exchange,
locator/catalog rechecks, lease checks or shutdown contract. The launcher keeps
the same interface through a re-export. This move creates no new HTTP endpoint,
credential source, runtime trust override or installation selection authority.

A runtime association must originate in that verified connection and match the
materialization's exact artifact lifetime tag and signed release fingerprint.
Persist intent before launching; retain unknown or interrupted launch custody.
A PID, absent listener, wrapper exit, informational version trial or partial
journal inspection cannot substitute for captured owner and stopped evidence.
Recheck signed source bytes, current policy, physical workspace/catalog identity,
materialized bytes and exact member modes before use and before retirement.

Retirement requires the captured bound stopped checkpoint and exclusive lifetime
lease. Persist the retired marker before deleting only exact known named/held
members. Refuse or retain partial, unknown, redirected, replaced or modified
material. Recovery must not infer ownership from a reused device/inode identity.
Release Windows handles before removing their owned directory, preserving
unknown directory entries. Exercise late descendants, wrapper/installer loss,
interruption, stale binding, substituted workspace, live custody, chmod drift,
normal retirement and more than eight successive controlled launch cycles.
Prior reader compatibility remains a separate qualification gate; this library
must not convert offline partial-reader evidence into runtime admission.


B3d first accounting stage persists a profile/release-bound runtime intent before
child creation and replaces it only with an opaque live owner capture obtained
through the reviewed native socket. It never creates a runtime or reconstructs
opaque authority from serialized receipts. Intent without capture is uncertain
and retained; duplicate or mismatched capture refuses. Persist runtime-observed
in the existing bundle authority journal atomically with the runtime custody
document so removal cannot resemble a fresh store and earlier bundle owners
refuse the new state. The bounded document covers at most eight materializations.
Current enrolled signatures, retained original bytes and exact prepared member
custody are rechecked for each accounting transition. This accounting alone is
neither selection, reader qualification nor retirement permission.


B3d accounting proof exercised six cases against the pinned fixed 5892.a product:
actual same-socket capture, duplicate intent/capture refusal, earlier bundle-owner
refusal, deleted custody-document refusal, killed pre-child intent retention and
refusal of a new intent while the previous one is uncertain. The generated
canonical run stops under its captured physical binding and releases all lifetime
leases. This is accounting evidence only; no automatic runtime adoption or
retirement implementation is asserted. An initial controller run saw incomplete
readiness and retained its private fixture; its cause remains unestablished.
Subsequent actual accounting and standalone canonical proof passed; bounded
controlled-child stderr diagnostics are now retained on readiness refusal.


B3d retirement consumes only a recorded opaque capture matching the exact held
materialization. Require its captured bound stopped checkpoint, current enrolled
signature and retained originals, exact named/held bytes and member roles, then
record retirement intent before releasing the caller's shared lifetime guard.
Acquire exclusive lifetime custody, recheck stop/bytes/identity, and durably mark
retired before deleting payload files. Unknown holders, substituted names or
bytes, incomplete evidence and interrupted retirement are retained and refused.
No retirement recovery reconstructs opaque capture from stored metadata.

Delete only six exact known payload members, never recursively. Prefer held
directory removal on Unix under the private installation/lifetime cooperation
boundary. On Windows retain the private directory with its durable retired
marker when exact target deletion cannot be guaranteed; report that residual
cleanup explicitly. Remove active bookkeeping only after confirmed payload
retirement, atomically preserving runtime-observed journal evidence even when
its bounded ledger becomes empty. Test normal reuse beyond eight launches,
late-child fence, held lifetime collision, replacement/unknown payload,
interruption at intent/fence/removal/commit, captured binding mismatch and exact
archive identity. Physical host qualification remains separate.


## B3e · Fresh live management after installer exit

A completed materialization may outlive its preparing installer while canonical
runtime descendants retain the required lifetime profile. Reopening management
must reverify current enrolled release authority, retained original archive and
qualified protocol, complete preparation record, exact physical profile, six
named and held member identities, bytes and roles under the installation lease.
Require the existing non-retiring recorded runtime association and a fresh opaque
`Captured` from the reviewed live same-socket exchange, matching every captured
binding field and the exact artifact tag. Serialized receipts and profile
inspection may locate an expected owner, but cannot manufacture a capture,
select a release, launch a child or establish stopped authority.

The reopened object retains the same installation and shared lifetime guards as
fresh preparation. It can subsequently enter the existing exact stopped and
exclusive-lease retirement path. Refuse unknown pre-child intents, incomplete or
retiring preparations, stale/different bindings, changed authority, original or
materialized bytes, role/mode drift and substituted names. Failure preserves
files and documents. Do not recover a dead owner or adopt a PID; supervised HTTP
continuity remains the separately governed #2514 contract.

Generated proof must drop the original materialization and installation owner
while the real native gateway/custodian retains its lifetime lease, reopen with
a fresh capture, and demonstrate that live retirement remains refused. Confirm
actual captured stop and successful exact retirement after descendants exit.
Include refusal for saved receipt alone, changed binding/tag, missing runtime
accounting, retirement intent, payload/mode/name drift and unknown intent. A
separate process-exit/management proof must distinguish library handle release
from actual installer death. This slice adds no production flags, trust/default
change, runtime adoption or prior-reader qualification claim.


B3e first library slice accepts a verified channel rather than a saved opaque
capture: reopening itself requests a fresh authenticated instance readback, then
compares the complete recorded binding. The generated controller drops both
original preparation and installation handles while actual canonical descendants
still hold lifetime custody, reopens management, refuses live retirement, performs
authenticated stop and retires the exact six members. Negative cases cover
unknown/malformed tags, extra inventory, byte/mode drift, same-byte replacement
and stopped/unavailable capture. Installation document bytes remain unchanged
through reopening and refusals. This is handle-release evidence only; actual
installer process-death, unknown-intent/retirement interruption and host-qualified
management proofs remain outstanding. No runtime or prior-reader adoption is
asserted.

B3e actual Linux process-exit proof passed at aaefc761a44ac52061468156a91a2985163ad627,
fixture SHA256 e137f58922251e423f9f9196190826360ba4472c67165c26d81006f102075286,
against unchanged fixed 5892.a archive a7d4020a2fc7969f9e90570f0839fc33295307b08d2a1e42544e0dd358edfc03.
The preparing installer exits 0 while the real canonical descendants remain
alive. A different manager process opens the installation and makes a fresh
verified connection/capture, refusing live retirement without state changes.
The explicit Linux controller retains the inherited lifetime pipe, acquires a
pidfd before checking retained parent/executable identity and exact payload hash,
then confirms canonical exit via that owned child before allowing retirement.
Six exact payloads retire with no residual directory. Private generated bearer
material stays on bounded local fixture pipes and is omitted from receipts.
This advances the earlier handle-release proof; physical non-Linux management,
unknown/interrupted recovery, full reader qualification, selection and production
admission remain separate outstanding gates. Distinct source review passed.

## Reader/activation preparation · W2 scope remains partial

Independent Linux W2 rerun used the coordinator's immutable source-built candidate
0855394271ff935d79d6c508534607931c461738, archive SHA256
c034145c5e9b778cdac3e3ee8e2b35d8efdd312616250020aad4df8d9976fd94,
with the reviewed #2479 d8d3c720 writer and 645e20cc closed archive verifier.
Frozen script digests and receipt live under
`/home/maxbarrass/projects/service-lasso/_verification/core2467/reader-preparation-08553942/`.
Actual guarded configuration writes, durable readback/replay, stale hash/revision
and unconditional-write refusals passed. Stopped inspection returned only the
explicit operator-workflow-command-v2 scope at generations 5 and 10, with unchanged
workspace/catalog bytes and identities. Three controlled canonical sessions exited
normally; the generated trial was removed after confirmed cleanup.

| Observed evidence | Remaining boundary |
| --- | --- |
| Exact six-member packaged candidate and closed pins | This separate archive does not qualify the fixed 5892 installer bundles |
| Actual configuration writer/reopen/replay | Other state writers and populated cross-ledger profiles remain unproved |
| Read-only scoped v2 journal inspection | No complete reader contract or selection grant follows from that scope |
| Controlled standalone canonical lifecycle | Installed bundle lifetime/activation and prior-slot rollback remain separate |

The current installer-qualified fixed bundles expose only the earlier scoped
operator-workflow-v1 inspection. Neither scope alone proves all lifecycle,
operation/workflow/command, Broker, metrics, queue, stdin, store and minimum-reader
requirements. Reuse the coordinator's #2425/#2479 contracts and wait for the exact
complete admitted profile before introducing runtime selection/activation authority.
Keep rollback freshness/floor, captured physical lane, current trust, original
archives, materialization and lifetime checks outstanding. No new reader-admission
API, persistence, trust override or production adoption was added by this proof.

### Updated candidate · bounded v6 observation

Independent generated Linux W2 reruns also passed for exact candidate
5eac84d70d702175853dc54baca3b361fe6765e5, archive SHA256
1f059af5aa75d14735aa5352de68935379da364d5cd950ce517c5eb6439ee87b.
The original frozen reviewed writer/verifier recipe passed unchanged. A separate
generated wrapper retained that original W2 inspection and additionally invoked
--inspect-stopped-history at both stopped checkpoints, verifying the exact v6
receipt, generation 5 then 10, minimumReaderVersion 1, metricsPresent false,
queuePresent false and selectionAuthorized false. Full bytes and filesystem
identities of workspace/catalog remained unchanged across both readers. Three
controlled canonical sessions exited normally before generated-root cleanup.

Frozen scripts, candidate/archive identity and receipt digests are retained in
`/home/maxbarrass/projects/service-lasso/_verification/core2467/reader-preparation-5eac84d7/`.
This fixture's absent metrics/queue does not independently prove their populated
profiles, protected enrollment, all minimum-reader/host contracts or compatibility
with the fixed installer bundles. The coordinator's distinct populated v6 proofs
remain separate evidence. No new reader-selection API, activation, rollback,
live adoption, production trust or installation persistence authority follows.

The exact v6 candidate lacks artifactCustody protocol1/required=true in its
source-built provenance. An actual product bundle_qualification invocation at
f39ca4a1 refused required_lifetime_protocol_missing before creating the evidence
root or starting a runtime trial; refusal receipt is retained beside the W2
observations. It must not substitute for the fixed required-mode bundles. A
reviewed exact composition of current readers with required lifetime hooks and
matching closed build provenance is still needed to advance installed runtime
qualification. No trust metadata or candidate bytes were rewritten to bypass
that admission boundary.

### B3e controlled installer kill

Extend generated management proof with an explicit test-only paused preparer
after its bounded private readiness/capture frame. The controller retains its
canonical lifetime pipe, acquires a pidfd before verifying the preparer's exact
parent/executable/digest, and kills only that owned preparer via the pidfd.
Confirm SIGKILL exit before fresh management; retain the existing subreaper,
canonical pidfd/executable verification, same-socket recapture and stopped
retirement requirements. The paused fixture must not read or close the inherited
canonical pipe and must never become a product execution mode.

Test completed custody, unknown intent and missing custody after actual kill.
Completed custody permits only the already-scoped fresh management and controlled
stop/retirement. Unknown/missing refuses without modifying installation files
or identities and retains uncertain evidence after confirmed canonical cleanup.
Keep existing normal-exit cases green, exact archive/fixture/source pins and
private-frame secrecy. No recovery, selection, migration or adoption grant follows.
