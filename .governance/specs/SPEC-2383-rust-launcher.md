# Canonical Rust launcher and distribution (#2383)

Active Development under #2379. This spec governs staged source integration;
it does not admit an installed default transition, production catalog changes,
release publication, or live workspace migration.

## Requirements

- **L2383-1 Command contract.** Keep a reviewed command/admission matrix against
  the existing TypeScript entrypoint. Canonical help and version must require no
  workspace, acquisition, credential or language runtime. Unknown commands and
  malformed flags fail before writes. Never claim full parity from a smaller
  command set. Maintain exact version/source/host identities for distributions.
- **L2383-2 Native composition.** Reuse the actual native gateway, policy worker,
  process custodian and existing updater; preserve their authenticated protocol,
  generation, effect serialization, lease and shutdown boundaries. No duplicate
  HTTP implementation, reduced test server, arbitrary PATH executable or Node/Go
  fallback may supply acceptance. Distribution identity binds every required
  component and extracted payload before execution.
- **L2383-3 Runtime compatibility.** Preserve services/workspace discovery and
  explicit overrides, serve/start/stop/restart lifecycle, noautostart, requested
  port and port-policy, diagnostics and stdin/process lifetime behavior. A staged
  implementation must explicitly refuse unsupported operations without mutation.
  Gateway changes require coordination with its current owner. Current integration
  needs: startup opt-out; requested listener/port policy; authenticated generation-
  bound instance discovery and lifecycle. None is granted by a path or PID alone.
- **L2383-4 Client catalog.** Compose #2405 without weakening its source-owned
  provider/repository/version/target/command/digest checks, private cache,
  credential projection, direct-origin validation or native image admission.
  CLI #114 archives supply generated candidate qualification only. Explicit
  on-demand acquisition, exact retained archive revalidation and offline reuse
  remain catalog-owned. No client is bundled or discovered through PATH.
- **L2383-5 Recovery.** Failed candidate acquisition, archive/payload identity,
  activation or readiness must leave the prior verified selection available.
  Re-selection must revalidate original archive and payload bytes before actual
  execution. A generated two-version rehearsal proves only that boundary; updater
  Core authority and catalog client authority remain distinct and unchanged.
- **L2383-6 Evidence.** Use fresh isolated workspaces and immutable candidate
  identities. Exercise actual native entrypoints with empty PATH, positive and
  negative commands, no-workspace informational paths, malformed input before
  writes, component substitution, catalog tampering, offline reuse and retained
  previous version. Host-specific execution and generated qualification are
  separately classified. Keep protected existing journeys and natural CI gates.

## Staged delivery matrix

| Surface | Current native source | Foundation obligation |
| --- | --- | --- |
| cli/tui | #2405 catalog-only launcher | integrate reviewed source and exact CLI114 archive trial |
| help/version | build-bound no-workspace global mode | exact archive/API candidate identity and default source rebuild proof |
| serve/start | held verified gateway/policy/custodian plus native start | preserve durable policy; explicit baseline bootstrap remains #2454 |
| stop/restart/instance | authenticated current-native-workspace binding and lifetime custody | preserve closure, stale/foreign refusal and prior-reader checkpoint admission; global registry parity unqualified |
| diagnostics and other TS commands | existing native APIs/individual tools | record parity explicitly; refuse absent command binding |
| Core updates | existing signed updater | preserve independent authority and verified rollback |

Full #2383 acceptance requires L2383-1 through L2383-6 and the runtime compatibility
matrix, not merely foundation compilation or launcher help. #2384 owns immutable
published release qualification; publication and installed default changes remain
separately authorized decisions.

## Native discovery and shutdown integration

L2383-3 uses a fixed private native instance sidecar under `.service-lasso`,
published atomically only by the current workspace lease holder. It binds an
opaque physical workspace identity, selected catalog identity, current random
supervisor instance and numeric loopback endpoint. It contains no credential or
PID authority. Readers validate the physical private namespace and compare an
authenticated live instance response with those bindings; a stale record, reused
port or unknown lease holder never authorizes an effect. The existing native
state journal and TypeScript registry formats are not reinterpreted or migrated.

Use the existing `/api/runtime/actions/shutdown` route with Admin authorization,
explicit confirmation and current instance/workspace/catalog binding. The actual
owner serializes admission, records the request under its lease before accepting,
then completes the same service shutdown path as EOF/signals. The policy worker
receives a bounded intent projection. Canonical stop waits for both endpoint and
lease release; restart may start only after verified closure. No PID-based kill,
unknown-owner adoption or unauthenticated reachability shortcut is permitted.
Concurrent requests, stale bindings, role/confirmation refusal, port reuse and
failed persistence require executable negative proof.

Native shutdown admission retains a bounded window of the latest 128 accepted
requests. Rollover may discard only older supervisor instances; the current
instance admission remains a replay guard, and stale-instance requests cannot
become authorized through rollover. Trim older records further when necessary
for the byte budget. Before 202, fit both the admission checkpoint and the actual
pending shutdown reconciliation documents with reserved headroom; refusal must
leave the checkpoint unchanged. Malformed committed or pending instance metadata
blocks opening before desired-state reconciliation, never becomes a fresh lane.

Before sending a credential to a discovered endpoint, require a fresh random
nonce and a fixed-domain ring HMAC proving server possession of the existing
selected API credential hash. Bind role, instance, workspace, catalog and endpoint;
introduce no separate key or endpoint authority. Keep subsequent credentialed
requests on that same verified socket, never reconnect or follow redirects
without a new proof. Recheck the private locator and lease before each exchange.
Free-lease stale records never receive credentials. Lost connections and reused
ports must refuse, including valid-looking foreign-instance replies.

Prior-reader admission may retire only this launcher's transient instance locator,
identified through its retained verified gateway child and private stdout protocol.
After that actual child exits, acquire the now-free native workspace lease and
verify the complete stopped checkpoint, physical workspace/catalog binding and
exact expected locator. Preserve control receipts and all user/runtime data.
Mismatched, live, malformed or foreign pending state stays fenced. The ordinary
gateway protocol remains unchanged unless its parent explicitly negotiates this
private binding event. EOF, signals and confirmed shutdown all require the same
safe retirement before the installed previous launcher can reuse the workspace.

Canonical start/restart must retain the legacy-visible fixed
`workspace-command.lock` for the actual gateway lifetime. Its existing legacy
PID/nonce/time fields remain readable by the actual TypeScript contender; native
custody additionally binds physical workspace and a closed protocol marker.
The wrapper owns creation until the verified child obtains custody. The gateway
must use the same legacy recovery sentinel to fence handoff before any runtime
admission, then replace only its captured record with its own actual PID.
Existing, malformed, foreign or recovering locks refuse native mutation; no stale
PID adoption is permitted. Wrapper loss must leave a live gateway's exclusion
intact. A private exact custody proof may admit this one otherwise legacy-named
file before native journal validation and reconciliation; ordinary open wrappers
must retain their existing refusal. Native stop/start inspection authenticates
the current owner rather than bypassing the lifetime lock. Restart reacquires
only after confirmed stopped owner exit and exact owned lock retirement. Prove
actual legacy contention in both directions, creation/readiness and wrapper-loss
windows, foreign replacement preservation and previous-reader continuity.

The candidate build version must agree across launcher information and the API
health, instance, discovery, MCP and diagnostic runtime projections. Bind it at
build time through a validated candidate version input and Cargo rebuild trigger;
default source builds retain the Cargo package version. Runtime environment
changes cannot override the compiled identity. Cargo package versions, updater
release authority and host admission remain unchanged. Product archive proof
must compare actual API and instance versions with the qualified archive version.

Explicit CLI baseline install/config/start compatibility is tracked separately
in #2454. Native start/restart preserves the durable native autostart policy and
never infers StartAll or baseline acquisition. Actual comparison: a fresh native
lane reports no started services; the TypeScript baseline transaction performs
ordered install/config/start and compensates partial or interrupted work. The
staged launcher remains unqualified for that baseline bootstrap parity.

Before restart shutdown, validate the captured complete startup/profile with the
actual verified gateway's private validation-only mode. That mode reuses role,
Broker, viewer, browser lifetime and catalog opt-in syntax checks, then exits
before binding a listener, opening a workspace/journal or spawning policy/service
children. It grants no workspace admission. Bad optional role collisions or
profile settings must preserve the existing live owner and checkpoint. Retain
resolved environment and exact components through the subsequent launch.


### Integrated direct MCP stdio teardown

A confirmed successful direct stdio Runtime shutdown must retire only its exact published
native locator after the real bound stopped checkpoint, while its Runtime still
holds the workspace lease. This supports consecutive SDK sessions on the same
workspace. Foreign, replaced or malformed locators and failed stop remain
retained and refused. Canonical wrapper retirement remains separate; unwrapped HTTP and stdio
owners retire only their own exact locator. Qualify the actual packaged gateway/policy/custodian bytes
with the unchanged SDK suite and explicit post-EOF locator absence; preserve the
observed pre-fix second-launch migration refusal as failed evidence.

The existing stdio transport treats EOF, incomplete/oversized framing and I/O
closure as end-of-transport, requests owned shutdown and exits zero when Runtime
shutdown succeeds. Retirement therefore attests a real stopped Runtime, not
valid transport input. Preserve this compatibility: test truncated input and
closed output with zero exit plus retired locator, separately from SIGKILL or
uncertain/failed Runtime shutdown, which retains evidence and refuses reopen.


### Unwrapped HTTP ownership continuation

The complete API integration suite exposed the same clean-reopen defect for
unwrapped HTTP gateways. Extend exact stopped-owner retirement to every gateway
without canonical command custody; preserve canonical wrapper retirement. Keep
all current integration tests unchanged. Prove consecutive clean HTTP and stdio
reopen, actual owner loss preserving locator bytes, uncertain shutdown refusal
and a successor locator left untouched. The lease and actual bound stopped
checkpoint remain mandatory regardless of transport input outcome.

### Windows canonical catalog namespace

Hosted native Windows job160711812031 at645e20cc failed six control fixtures
during publication: Inventory canonicalization produces a VerbatimDisk catalog
path while strict workspace traversal accepts ordinary Disk prefixes only.
Correct only physical catalog identity lookup, preserving Inventory/Saved path
spelling and the existing workspace traversal boundary. For canonical local
extended-drive catalogs, traverse both the exact and equivalent ordinary drive
spellings without following reparse components and require equal held physical
identities, then recheck before returning the identity.

Reject UNC/device/relative/parent paths and ambiguous component spellings; do not
strip arbitrary prefixes or normalize stored authority. Workspace opening must
continue refusing extended namespace input. Prove ordinary/canonical identity
equality, alias and malformed namespace refusals with a healthy positive control
after each, plus all publication/shutdown/retirement controls. Actual Windows
execution is required; Linux proofs alone do not qualify this correction. No
credential, locator, lease, lifecycle or reader trust rule is relaxed.

Native workflow checks must place every Cargo build/test/Clippy target outside
the exact source checkout before packaging clean-source preflight. Set the check
step target under runner.temp for Linux and Git Bash Windows; preserve explicit
external startup/product targets and strict clean-source refusal.

Windows native EOF failures must retain fatal teardown/EOF requirements. Report
only closed static failure phases for tree teardown, marker cleanup and captured
pipe EOF; never expose service output, paths or arbitrary remote error text.
Phase diagnostics are not a successful native qualification or an EOF repair.

Windows gateway-directed console break must reach the gateway handler while its
private API worker and process custodian remain under their original pipe/owner
shutdown protocol. Spawn those private children in separate console process groups;
retain job containment, positive capture EOF and nonzero-exit refusal. Qualifier
failures identify the attempted EOF, signal or command visit. Actual native console
break and full archive proof remain required; cross-compilation is insufficient.
EOF must continue to revoke private child custody when the parent disappears.

Confirmed shutdown must tolerate its own verified wrapper retiring the exact
locator after the accepted 202 response. Validate each observed locator once;
absence requires the captured physical workspace/catalog and actual stopped
checkpoint. Poll the bound stopped checkpoint under its exclusive lease, waiting
only for typed lease contention within the existing shutdown budget. A free-lease
observation cannot substitute for acquisition. Foreign records, changed physical
roots, malformed state and uncertain checkpoints remain refusals; never resend
shutdown, reconnect with credentials, delete a foreign command lock or infer
success from disappearance alone. Prove legitimate retirement and lease contention
without weakening stopped/lifecycle/listener checks.

Unconfirmed native launch diagnostics may name only a closed internal phase on
stderr. Never print underlying error text, credentials, service data or paths;
JSON lifecycle output and refusal semantics remain unchanged. Diagnose exact
archive restart repetitions before qualifying a cleanup-race correction.

A handed-off wrapper no longer owns the command record and must not create the
legacy recovery sentinel during Drop. Verify ownership before any sentinel write,
then retain the existing serialized recheck before exact-name removal. An owned
retirement still uses the sentinel; a foreign/replaced/handed-off record remains
untouched. Prove the previous wrapper's Drop leaves the active owner namespace
unchanged and preserves the successor record under late cleanup.

Command-custody acquisition can observe the verified retirement sentinel after
its old command name disappears. Within the existing three-second start budget,
retry only typed Busy/AlreadyExists errors from that pre-spawn acquisition; no
new retry is allowed after a child launch or uncertain service effect. Foreign
sentinels remain blockers and are never removed by the successor.

The command-name-present shortcut is not retry authority: a later launch failure
may already have effects. Remove that shortcut entirely. All start retries must
satisfy the typed pre-spawn acquisition predicate, pre-output gate and original
three-second budget; unrelated phases refuse even if the command name exists.

Restart retains its captured stop binding privately, never in an expanded public
receipt. Name/locator absence is not prior-wrapper completion: retirement removes
the locator while the previous wrapper may still hold the State lease. Before
starting a successor, acquire that exact workspace lease, require the bound real
stopped checkpoint and retired locator, then require both existing command and
recovery names absent. Wait only for typed contention within the existing cleanup
budget, refuse every observed changed locator, and preserve physical/catalog,
malformed/pending and foreign-name refusals. Do not broaden launch retries.

An Active owner appearing between cleanup and successor launch is an intervening
owner for restart, never an already-running success. Reject it before reading its
service inventory; ordinary start remains idempotent. Bound retirement additionally
requires both fixed native locator and pending-publication names absent under the
same State lease. A valid pending record is not completed retirement.

### Generated macOS fixture path identity

Launcher control tests create their owned temporary root beneath the existing physical temporary directory on macOS. The host temporary-directory alias is resolved before generating any workspace; strict production caller-path validation remains unchanged. Native macOS execution is still required, and Linux tests do not count as macOS qualification.

### macOS control-fixture qualification correction

Inherited Core control tests in #2665 generated-readers darwin-arm64 job
160970354811 refused UnsafePath in the shared fixture before any reader proof.
That fixture used the macOS aliased temporary-parent spelling. Resolve only the
existing owned TempDir parent under cfg(test)/macOS before deriving workspace,
catalog and fake custodian children, matching the earlier launcher fixture fix.
Production path policy and every non-macOS spelling remain unchanged. Linux
controls and strict checks are required locally; native macOS rerun remains a
separate hosted gate, and the failed job grants no qualification.

### Direct-owner Windows fixture admission

The direct HTTP owner fixture must create its workspace using the same private
workspace constructor as the gateway startup tests. This tests real Windows ACL
admission and leaves production permission checks unchanged. Actual Windows
execution is required before claiming the control passes.

### Owner decision: crash recovery admission (2026-12-29)

The owner permits automatic recovery only after verified ownership and full
process exit. Recovery must retain refusal and evidence when identity, custody,
complete process-tree exit or safe state cannot be established. A PID alone is
not authority; foreign and successor locator bytes remain untouched. The queue
crash replay must recover the interrupted operation as unknown_after_crash
without duplicate effects. Prove verified recovery and ambiguous cases with the
existing failure assertions intact. This decision specifies an admission outcome;
it does not establish that existing locator or lease data proves ownership.

Recovery design constraint: the owner must durably bind its exact locator to an
exclusive generation-specific lifetime guard before publication. The matched
private worker must retain that guard for its full lifetime; recovery requires
exclusive reacquisition under the workspace lease, the unchanged exact locator
and binding, and the existing successful service custody teardown proofs before
any locator retirement or reconciliation. Missing, mismatched, malformed or
partially published binding, a still-held guard, dirty custody marker, or changed
locator refuses without altering the evidence. The guard grants no process or
workspace authority by itself. Previous readers must refuse an unretired lane;
clean retirement must remain compatible with them. Prove these ordering and
refusal properties using actual worker/process lifetimes on Windows and Linux,
including held guard, substituted locator and interrupted publication cases.

### Retained supervisor continuation (#2514)

Owner decision 2026-12-29 permits interrupted HTTP recovery only for the exact
prior owner under verified retained-supervisor continuity and verified full
worker/service exit. Reuse the existing #2514 `e43d8e37` private framed owner
continuation, exact physical locator and catalog binding, lease recheck and
rotation controls, adapting only this PR's existing source. The original #2514
checkout and private history remain unchanged. Ordinary unwrapped HTTP and
stdio owners retain their existing crash refusal and evidence. A missing,
foreign, malformed, pending or unverified binding never authorizes recovery.

The supervised current-worker lane adds a private generation guard, held by
the matched worker. Before worker spawn, a durable marker and pending binding
fence the exact prior locator; after the worker acquires and acknowledges its
physical guard, arm that binding before admitting effects. A resumed supervisor
must prove prior parent material, recheck exact locator and namespace under the
exclusive lease, reacquire the matching guard, and prove service-tree custody
released before journal recovery or effects. Pending, ambiguous and partial
transitions refuse without mutation. Clean shutdown retires exact locator and
guard before removing the durable marker. Replacements must repeat the pending
and armed transition. Legacy signed updater workers lacking this protocol remain
compatible only on unguarded lanes and never authorize crash recovery. Prove
prior-reader refusal and clean reopening, foreign and successor evidence, held
guard and pending/journal failures, three supervised kill cases and all #2514
refusals, plus queue unknown-after-crash replay without duplicate effects.

### Closed shutdown failure phases

Generated Windows archive job 162170637571 at merge candidate `ae0ae35` reached
canonical command-stop and returned `native_shutdown_unconfirmed` before the
lifecycle qualification. To distinguish owner selection, service inventory,
shutdown admission and terminal observation without weakening refusal, stderr may
report only a closed internal failure phase. It must never print underlying error
text, credentials, paths or service output; JSON receipts and all shutdown,
locator, lease and stopped-checkpoint requirements remain unchanged. Native
Windows execution must identify the phase before any correction is qualified.

### Protected Broker supervised continuation (#2318 integration)

The retained-supervisor HTTP profile may use an already-enrolled protected
Broker workspace on the same exact physical lane. It must retain all Broker
origin, private inventory, initialized-state and credential-bound status checks,
as well as the parent secret, exact prior locator, committed guard, worker exit
and service-custody requirements. A resumed protected lane validates retained
parent and workspace lease before reading its origin, and proves worker and
service exit before the Broker status round trip or runtime reconciliation.
A missing or mismatched Broker profile, target, credential, locator, marker,
guard or supervisor binding refuses without adopting or overwriting evidence.
Ordinary crash reopening, writable-catalog combinations and legacy updater
continuations remain refused. Prior readers must not acquire a retained locator.
Qualify with the actual generated protected Broker and metrics-interruption
journey, negative controls and native host evidence; a fixture or mock alone is
not proof of the protected integration. The generated metrics
interruption and prior-reader rollback journeys explicitly select initialized
retained-parent custody, while Fresh and unrelated setup journeys preserve their
existing ordinary profile. They test wrong or missing parent and Broker bindings,
ordinary reopening refusal, unchanged locator evidence, and exact pre-owner
prior-reader recovery before allowing the bound resume.

Fresh ordinary setup keeps its original exact initial vector and publishes no
native locator; Fresh supervised admission refuses. An initialized protected
owner with no lifecycle document may retire only its own exact locator after
clean shutdown, a still-initialized private Broker inventory, and an empty
in-memory desired/owner/pending/live set under the same lease. An initialized
supervised start first establishes a real stopped lifecycle checkpoint before
publishing its locator and acquiring the worker guard. No absent or uncertain
checkpoint authorizes interrupted recovery.

### Windows live lease observation

Hosted job 162173294061 established that the inaccessible live lifecycle hash
member is the native workspace lease, held under Windows byte-range locking.
For this exact zero-length file only, the generated rehearsal must observe a
regular non-reparse single-link file with stable physical identity and size,
and explicitly prove typed lock contention while the owner is live. After the
confirmed owner has retired, it must acquire the same lease and read its full
empty-content digest. Any nonempty, replaced, unlocked-while-live, malformed or
other unreadable member remains a hard failure. The no-mutation assertions and
all runtime lease, locator and shutdown checks remain intact.

### Windows locked fixture inventory

Hosted job 162193663497 exposed additional live locked members. Generated
lifecycle proof must account separately for the exact empty workflow owner lease
preserving physical identity, typed live contention and full retired readback.
The ordinary lifecycle fixture has no worker guard; a guard in this fixture is
not exempted from full byte observation. The service custody marker is nonempty
while live and becomes empty at clean teardown: the owning custodian must verify
its exact bytes using its retained locked handle after publication and before
truncation, then successfully release custody. The fixture must bind each live
observation to that physical marker, verify the expected fixed length and stable
metadata and lock, and read the empty digest after confirmed retirement. Other
unreadable, substituted, redirected, or ambiguous members fail; no unlock window
or generic unreadable-file exemption is permitted.
