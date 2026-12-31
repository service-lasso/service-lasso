# SPEC-2202 · Native Service Lasso migration

Active · Development · 23 December 2026 · #2202 · reference d4d02cef

## R0 · Approved architecture and evidence (#2202)

The owner approved the independent supervisor, replaceable Rust Core and
native updater after reviewing the split and its trade-offs. Extend the
SPEC-2185 and SPEC-2194 pilots through separate opt-in native paths. Keep
their fixture contracts usable. No release, live workspace handover or
default switch is implied by a development merge.

One unprivileged supervisor owns each workspace lease, service handles,
reservations and active generation. Only the authorized generation may commit
mutations. Core owns policy and API behavior. Neither component requires
JavaScript. Keep embedded Node consumers supported separately. A combined
process would lose handle custody when the API exits. The separate processes
require authenticated private channels, fencing and explicit fail-closed
recovery. The local test driver never grants remote process authority.

Use separate locked Rust library manifests for independent changes. Exercise
Linux and Windows natively. Record macOS evidence separately. Use only
isolated temporary workspaces, synthetic credentials and owned processes in
development. Fail visibly on unsupported inputs, preserve unrelated files
and never claim compatibility solely from compilation, fixtures or mocks.
Each workstream requires independent review, normal develop checks and
integrated replay. Record gaps and keep the parent open until resolved.

## R1 · Workspace custody and state (#2203)

Implement lasso-state in rust/state. Provide a nonblocking exclusive OS lease
for a caller-selected workspace, durable monotonically increasing generations,
expected revision checks and atomic journaled native writes. Validate owner,
identity, sizes, schema versions, duplicate keys, containment and redirected
paths before use. A second writer and stale operations must fail. Reopen
after interruption at each commit step and recover deterministically or
block. Preserve prior accepted writes. Prove the lease releases on process
death and cover stale metadata, corruption and missing files.

Read and validate existing TypeScript ownership, generation, instance,
startup and endpoint records without adopting PIDs or rewriting originals.
Preserve custom roots. Test existing-format fixtures against reference
readers. Keep native changes isolated until migration and restore tests
prove compatibility. R4 must reconcile both runtime ownership models before
admitting writes to a migrated workspace.

## R2 · Catalog and acquisition (#2204)

Implement lasso-catalog in rust/catalog. Honor SPEC-2177/2178/2179 and
existing service manifest, host and pin semantics. Separate browsing from
installation authority. Select exact architecture, permitted legacy OS or
default only as defined by the existing selector. No architecture guessing,
bundling or acquisition at application startup. Acquire only requested,
approved artifacts. Use bounded downloads, secure transport and redirect
policy, verify pins before extraction, validate members, paths, file types
and expanded sizes, stage privately and publish atomically with a receipt.
Revalidate on reuse. Preserve working installations on failure. Exercise
real manifests and cold, warm, offline, wrong-host, invalid archive,
interruption, corruption and failed-replacement paths. Use local disposable
fixtures for fault injection. No general remote command endpoint.

## R3 · Native service custody (#2205)

Implement lasso-process in rust/process. Only explicit trusted launch specs
from policy may supply executable, argv, cwd and environment. Bound health
waits, output buffering and shutdown. Own direct processes and descendants
through OS facilities, including Windows jobs and appropriate Unix tree
custody. Reject collisions and unproven termination authority. Distinguish
parent death from engine replacement. Prove real child and descendant
cleanup, inherited output, health failure, restart, port conflicts, unrelated
process safety and abrupt owner exit or explicit safe recovery. Document
platform limits. Never kill by bare persisted PID. R4 owns cross-restart
reconciliation, restart policy and generation checks.

## R4 · Integrated native runtime (#2206)

Connect R1–R3 to the Rust planner and supervisor. Preserve service roots,
manifest and lockfile behavior, config materialization and dependency order.
Provide start, stop, restart, status, logs, health, retry policy and service
updates. Persist startup transitions through reconciliation, allocation,
configuration, spawn, ownership persistence, readiness and generation commit.
Reconcile after supervisor death before mutations. Test crash points, port
release, idempotency, simultaneous requests, lost ownership and full teardown
with a real disposable stack. Require correct operation with Node absent.

## R5 · Client and authorization parity (#2207)

Inventory reference routes including aliases and dynamic dispatch, CLI,
operator/v2, streams, MCP, SDK and client-visible errors. Compare by journey.
Preserve authentication, permissions, confirmations, Broker custody, audit,
durable idempotency, cancellation, scheduling, workflows and redaction.
Port actual reads and mutations and verify unchanged Admin, CLI, TUI and
MCP clients against real native endpoints, including denials. Preserve
existing Node object semantics in the separate embedding path pending
explicit versioned migration. No JS fallback inside native mode.

### R5.2246 · Managed workflow execution and scheduling

`lasso-workflows::automation` owns a single-writer, atomic durable execution
ledger in a caller-selected isolated directory. Policy remains gateway-owned:
every action requires an explicit executor authorization before effects, and
executors expose approved native actions only. Persist an in-flight claim before
a leaf effect; restart marks uncertain work failed rather than replaying it.
Bound plans, ledger size and per-tick work. Persist deterministic occurrence IDs,
interval and supported UTC minute cron schedules; reject unsupported schedules.
Cancellation is durable between ticks, failures skip dependent success steps but
retain always steps. Controlled-clock, no-Node automation tests must demonstrate
real isolated filesystem effects, restart, dedupe, authorization and cancellation.
An OS lease prevents concurrent engines. No arbitrary command interpreter,
confirmation bypass, live workspace adoption or release authority is introduced.

### R5.2251 · Authenticated native action runs

The gateway admits and reads runs at the reference
`/api/services/{serviceId}/actions/{actionId}/runs` path and lists service runs
at `/api/services/{serviceId}/actions`. Native execution is cooperative: admission
returns a persisted pending run, whose status is read on the same collection.
Admin identity, explicit `confirm: true` and an identity-scoped idempotency key
are required. Client actor metadata never grants authority. Cancellation is
`POST /api/workflows/runs/{runId}/cancel`, also confirmed and Admin-only.

A native leaf is an explicit `mode: built-in` action with `nativeAction` equal
to `start`, `stop` or `restart`, acting only on its declaring service through
existing lifecycle custody and policy. Workflow containers compose these leaves.
The reference currently has no executable built-in leaf names; this is an opt-in
native capability, not an alias for command execution. Commands, handlers, payload
references, arbitrary process inputs and unrecognized policies fail closed.

Scheduled admission uses the reference action-run body `source: scheduler`,
`workflowId` and `scheduleId`; only an enabled manifest schedule with supported
UTC minute cron, skip-if-running concurrency and record failure policy is admitted.
SPEC-2279 extends this #2251 baseline with declared five-field/IANA calendar
admission and explicitly bounded concurrency/failure policies. It preserves
legacy v1 default-policy families and fences policy-aware writes as version 2;
its gateway retry attestation is limited to definite pre-dispatch state refusal.
The workflow identity must match the registry, and parameters must match the
declaration. No automatic adoption of discovered schedules occurs. The admitted
family retains its slot, definition and authenticated owner binding across gateway
restart; existing occurrence IDs deduplicate ticks. Each tick revalidates the current
manifest, owner and per-action state/permission before dispatch. Uncertain claims
retain the R5.2246 fail-closed recovery behavior. Policy-child replacement preserves
service custody; full gateway shutdown follows existing runtime shutdown/recovery.

An unattended generated-fixture proof must observe real supervised lifecycle
effects, pending and completed identity across gateway restart, policy restart
without service PID change, cancellation, duplicate admission, unauthenticated and
observer denials, confirmation and unsupported-action denials, current definition
revocation, private responses and isolated teardown. Native Linux and Windows CI
are required; a Linux local pass alone does not qualify Windows or full migration.

## R6 · Native delivery and self-update (#2208)

Separate service catalog pins from Core signing authority. Require signed
fresh channel metadata, exact host, provenance, compatible schemas and
verified bytes. Provide versioned staging, notify by default, explicit opt-in
automatic activation, pause, pins and maintenance windows. Respect package
manager ownership. Journal trial, drain, switch, validate, commit or revert.
Quarantine failures. Keep an offline known-good version. Test interrupted
downloads, revoked or stale metadata, post-readiness death, power loss,
locked files, incompatible state and failed restoration. Never overwrite
accepted state with an older backup. Use isolated test signing identities.

## R7 · Adoption decision (#2209)

Qualify the integrated native installation without Node or build tools.
Capture compatibility, performance, sustained load and recovery evidence by
host. Exercise reversible handover on disposable copies with verified backups,
an explicit stop of the old owner, exclusive new custody and rollback to
the previous owner. No two writers. Preserve TypeScript recovery until
explicit retirement. Publication, default selection, production handover,
and GA remain owner decisions under the release overlay.

### R5/R7 unattended acceptance (#2244–#2253)

Run a single command from a clean checkout. Provision locked test dependencies
and disposable identities, services, time and data automatically. Provide a
separate offline black-box proof using only packaged Rust binaries. Check real
HTTP and MCP requests including negative cases, replay and redaction. Emit
machine-readable results, fail on inventory drift or missing required proof,
and distinguish focused checks from migration qualification (#2244).

Exercise browser login through logout (#2245), workflow effects and scheduling
across restart (#2246, #2251), and copy-only production-format migration with
verified backups and old-reader rollback (#2247). Compare reference HTTP
dispatch and MCP profiles (#2248, #2249), durable operations (#2250), service
declarations and Broker behavior (#2252), then qualify installation, update
and client journeys (#2253). Static discovery alone cannot satisfy behavioral
parity. No live workspace, identity provider, cutover or publication is required
or authorized by these proofs.

### R4/R5.2265 · Declared execution providers (#2252)

Resolve `execservice` only through declared @node/@python/@java provider services.
Require explicit provider installation and verified configuration before resolving
consumer execution; use the verified provider executable and consumer argv, never
provider version-probe argv or ambient PATH. Reject provider chains and unknown
providers. Provider readiness reflects installed/configured state without spawning
a daemon for role=provider. Keep provider environment below consumer overrides. Automatic retry uses the
same provider readiness contract, including changed/missing provider inputs,
without requiring a provider daemon.
Inventory checked-in declarations and preserve fail-closed denials for unsupported
interactive, Broker secret mutation and isolation requirements until their actual
native proof is present; an inventory is not behavioral qualification.

## R1.2723 · Interrupted journal publication (#2723)

The Linux native writer must publish a complete, synced journal atomically before it
can publish the next state generation. Interruption during journal creation must
leave only the existing non-authoritative candidate slot, so both current and
older readers can discard it under their existing lease and validation rules.
An existing malformed or contradictory authoritative journal remains a closed
failure with its original bytes preserved. Preserve reader fences, accepted
state, stale-writer exclusion, receipts and no-replay semantics. Verify actual
process death at publication boundaries, including retained operation data;
separate observed reproduction from any uncollected hosted failure.

## R1.2723.1 · Guarded continuation after an interrupted publication (#2723)

Generated Linux crashes reproduced an active worker guard and a complete journal
with head at its after generation and accepted state at the before generation with
or without a matching accepted temporary file, or accepted at the after generation
while the journal remains. Current guarded open refuses before recovery. Preserve
that refusal and every existing byte while custody, the journal, or full owned process
exit remains unproved; a locator, PID, listener closure or free guard alone is not a
whole-tree exit witness. Never invoke ordinary mutating recovery merely to discover
whether continuation is authorized.

First add separately exercised, bounded diagnostics and deterministic generated
controls that preserve the unchanged direct hosted queue trial. Classify only fixed
publication stages and equality/validity outcomes without emitting paths, identifiers,
keys, document contents or process data. Compare interruption at each journal, head,
receipt and cleanup boundary, including all three reproduced intervals, with a settled
postcommit control. Use only fresh owned disposable fixtures and positively observed
custody and complete descendant exit; unknown disposition is refusal, never a reason
to retry until success. Preserve original failed evidence independently.

The generated overlay source must use the configured temporary directory, so a
caller can keep all owned fixture data inside its approved scratch root.

A separately built, generated-only Linux gateway control may use the existing
synchronous runtime observation after `ownership_persisted` returns from the complete
state commit. A private, explicitly owned control channel signals that fixed point and
blocks its actor until the fixture kills it, so no subsequent actor write can intervene.
Bind the event to the exact fixture invocation, expected actor, generated request and
service through a private single-use authenticated handshake; reject stale, duplicated
or unrelated events before inspecting state or killing. Do not emit its identifiers or
secret. Observe the corresponding head/accepted bytes and generation while that actor retains
its lease; do not acquire a competing lease. Check bounded exact contents, physical
identity and absence of publication artifacts. The control channel must not be inherited
by the API, custodian or service, must use bounded failure/cleanup, and must never enter
a normal shipping build. Test-owned containment must begin before launching the gateway,
prove no unrelated child was adopted, retain exact root custody, and observe every
fixture descendant exit before one authenticated continuation; running services, unknown
children, missing acknowledgements or uncertain disposition refuse. If a Node controller
remains alive, the isolated subreaper must hold its exact identity, positively stop the
entire thread group at a fixture-controlled barrier with no in-flight or possible spawn,
and check all subreaper/controller task identities and child lists through reaping and
reparenting until only that same stopped controller remains and has no children. Prove
the no-in-flight-spawn condition from the controlled harness; inaccessible or changing
task sets, other children or uncertain stop/exit refuse. Resume the controller once only
after that proof. Alternatively, an isolated test-owned subreaper may directly spawn only
the supervised gateway while the Node controller stays outside its descendant tree: prove
subreaper setup and initial ECHILD, retain the original gateway identity, forward only bounded
private non-inherited fixture channels, verify commanded root death and reap every adopted
descendant until actual ECHILD before reporting success. No other wrapper child or untracked
external reparenting/privileged interference is permitted. Any unexpected child, failed wait,
timeout or uncertain root disposition refuses; never adopt or signal a foreign process.
Retain the existing
unmodified direct queue trial and its exact replay/no-extra-effect assertions. Separately
exercise genuine in-flight publication interruption with guarded refusal and unchanged
bytes. The controlled postcommit result is not a product continuation witness and does
not replace the in-flight trial or authorize recovery from its evidence.

Any future continuation repair requires an independently reviewed read-only validation
under the original native lease: authenticate the supplied prior-owner continuation and
exact locator, validate the complete bounded journal and snapshot/reader transitions,
bind the worker guard and physical identity to the same validated generation, and
establish that the relevant owned tree is fully exited before any settlement. Revalidate
all held names, bytes and custody immediately before mutation; uncertainty, contradictory
or incomplete evidence and unverified exit preserve the whole tree unchanged. The normal
untrusted/unauthenticated open and offline inspection must remain fail closed. If the
current supervised protocol cannot furnish an actual complete-tree witness, stop and
specify that prerequisite separately; do not infer it from elapsed time or a lock.
Proof must include actual crash phases, live/unknown custody denials, tampering and prior
reader controls, unchanged trees on refusal, actual Linux hosted queue and adjacent native
state gates. The evidence does not attribute uncollected historical failures.

## R1.2751 · Windows interrupted journal publication (#2751)

On Windows, stage the complete journal in the existing non-authoritative candidate
slot, flush it, and publish that same held object relative to the held state
folder without replacing any existing journal. Never reopen a caller-selected
path to publish or remove an unowned object. A hard exit during staging must
leave no partial authoritative journal; prior readers may discard the candidate.
An existing corrupt or contradictory journal remains a closed failure with its
bytes preserved. Preserve reader fences, accepted state, stale-writer exclusion,
retained operations and no-replay semantics. Verify real native Windows process
termination during partial staging and at durable phases, with ownership and
complete process exit established before recovery; keep platform, architecture,
reader and candidate identities explicit. Linux behavior remains unchanged.
macOS is a separate native-evidence follow-up, not a Windows proof.
