# Supervised native recovery doctor (#2416)

Development under #2379, #2248, #2415 and TUI #374; SPEC-2202 R4–R7.
This issue owns standalone execution only. #2440 owns implicit restart doctor
hooks and their separately reviewed lifecycle authority; existing launch gates
continue to refuse those declarations until that integration is proved.
Source contracts are the actual TypeScript doctor declaration/execution/history,
operator preview/execute/read/cancel routes, and actual typed client reader.

## Requirements

- DR1: Parse actual manifest-owned `doctor.enabled`, `steps`, `timeoutSeconds`
  and `failurePolicy`; each step selects its own command/args/cwd/env/timeout/
  failurePolicy. Validate bounded steps, bytes, duration and supported native
  executable inputs before granting execution. Reject unsupported declarations
  explicitly; never accept caller-supplied commands, paths or environments.
- DR2: Issue service-scoped doctor grants only after real native preflight.
  Bind actor, credential, definition, workspace generation/epoch, executable
  content and all resolved inputs. Generic operator preview and execute require
  the exact confirmation and service lifecycle/logs/read authority. Wrong role,
  changed declaration/file/source, expired confirmation and stale identity have
  no effect. Policy workers receive only bounded public source and request shape.
- DR3: Execute steps under an owned process task with bounded output, timeout,
  process-tree teardown and asynchronous cancellation. Preserve actual failure
  policy and distinguish success, failure, timeout, cancelled and uncertain
  process ownership. Never terminate an unrelated persisted PID or automatically
  retry an ambiguous task. Broker effect fences apply before launch and each
  subsequent effect when integrated with #2300.
- DR4: Persist intent before first launch and committed operation/history facts
  before reporting success. Durable read/replay never repeats an effect; after
  interrupted owner recovery, unfinished work is explicitly uncertain/cancelled
  according to proved custody. Failed persistence cannot expose uncommitted
  success on replay. Public history contains counts/status/phase/timestamps only,
  with no commands, parameters, raw output, environment, credentials or paths.
- DR5: Exercise actual generated local execution, success/block/warn/continue,
  timeout, cancellation, drift/refusal, restart/reopen and crash boundaries.
  Compare unchanged reference semantics and invoke the actual typed client.
  Preserve #2415's explicit missing doctor-history gap until actual integrated
  restart doctor behavior is proved; no invented empty success events.

## Ownership and dependencies

Own dedicated `rust/core/src/runtime/doctor.rs`, `rust/api/src/doctor*.rs`, native
tests and generated acceptance proofs. Sequence runtime/API/gateway/operation
wiring with #2340 (asynchronous task ownership), #2415 (read grants/history),
#2380 (durable operation receipts) and #2300 (Broker effect fences). Stage pending
dependencies only in disposable compositions, never modify another issue tree.
New branch comes from current develop; target `/tmp/sl-2416-target` is isolated.

No live service, host migration, arbitrary hook authority, release or deployment.
Unsupported interpreter/provider/privileged backends stay explicitly refused
unless separately proved within this contract. No implementation, passing proof,
client adoption or completion is claimed at the spec-first checkpoint.

## Native owner checkpoint

The first native owner validates explicit manifest programs, hashes executable
bytes and resolved inputs, bounds 32 steps/300 total seconds and runs the existing
nonblocking OwnedTask controller. Current support accepts literal bounded native
arguments and source-relative existing directories; interpreter/file-input and
outside-source cwd semantics are explicitly refused. Ambient environment is not
inherited. No HTTP grant, restart doctor integration or full parity is enabled.

Real generated native tests pass block/warn/continue, private-output suppression,
timeout/cancellation with an actual descendant listener torn down, program drift
and malformed declaration refusal. The separate doctor-runs-v1 document carries
intent before launch and committed completion counts. Interrupted prepared or
running records recover as unknown_after_crash, fence automatic startup and block
new effects; no ambiguous work is relaunched or treated as a successful receipt.

An actual previous native reader built from signed #2415 head
6603910db575e6ab7566d018e1270124226bba55 performs real stop/shutdown writes and
reopens around both completed and unresolved doctor documents. It preserves the
new document byte-for-value, including a still-live tree retained under explicit
test custody. The new reader remains fenced before and after that known owner
is cancelled and its listener disappears. This proves preservation, not execution
support in the old reader. API actor binding, committed-history projection,
fault injection, Broker composition and protected delivery remain pending.

Review hardening reserves pending record bytes in the actual committed document,
then releases that padding for terminal/unknown status and counter expansion.
Admission checks both the 65,536-byte doctor document and complete 256-KiB native
snapshot with generation headroom. Tests fill each distinct quota and prove
refusal before process effects or generation writes. Terminal count/status
contradictions and non-hex doctor commitments fail closed on reopen. Aggregate
preflight hashing is capped at 32 MiB, with one hash per repeated program path,
instead of 32 separate 512-MiB reads before each step. Supported larger or file
input backends remain explicitly unavailable until separately qualified.

A real final CandidateSynced write failure prevents committed or same-owner
success replay; reopening retains unknown custody without repeating the process.
Seven focused native tests, strict all-target Clippy and formatting pass. The
explicit pinned old-reader preservation test passes separately; subprocess kill
matrix and HTTP integration were pending at that checkpoint.

The actual child-kill matrix now passes prepared, launch-intent, admitted live
tree, final CandidateSynced, JournalSynced and Published boundaries. The parent
kills only its spawned child; admitted-tree proof first observes its actual
descendant listener and then confirms custodian teardown on creator loss. Only
Published reopens as succeeded. Other points retain unknown/fenced custody,
with zero effects before launch or one observed effect after launch and no repeat.
HTTP integration and actor-scoped operation claims remain pending.

## Standalone HTTP checkpoint

DoctorClaim now commits request fingerprint, actor/credential scope commitment,
source generation/epoch/definition and distinct doctor-plan/doctor-operation IDs
in the same native intent transaction. Typed claims are validated on reopen;
there is no second API journal or uncommitted result cache. The native HTTP owner
retains OwnedTask, checks session/worker authority and serves exact generic
preview/execute/read/cancel paths. Request bodies, including malformed doctor
namespaces, remain in the supervisor; the worker receives closed shape/source.
Read/cancel queries omit unrelated service projections. While a doctor owns work,
other mutations and queued workflow dispatch are held; reads remain available,
and MCP busy refusal preserves its JSON-RPC error envelope. Existing pending or
uncertain operator work prevents admitting a new doctor. No response is cached.

Generated actual native HTTP and unchanged TypeScript reference pass block/warn/
continue, timeout, exact public preview and actual process counts. The reference
proof found and removed an initial unsupported `ignore` spelling. Wrong body,
role, source/program or confirmation refuses effects; scoped replay, cross-service
key collision, owner reopen and credential rotation are exercised. Native cancel
and session revocation tear down an actual descendant before committed cancelled
facts. Native process output and invocation details stay private.

The unchanged Go/reference operation contract forbids an advertised doctor cancel
flag. Default cancellationSupported remains false; native cancel has standalone
proof and is not Rust-client negotiation/adoption. The HTTP script's explicit
--native-only development mode uses the existing definition reader and makes no
typed recovery-grant claim. Default mode requires real fleet recovery and an
immutable actual Rust client, pending disposable composition with #2415. Current
native startup still refuses implicit doctor-bearing lifecycle policy. Integrated
restart doctor semantics, Broker/every-effect fences (#2300), linked journal
ordering (#2425), full typed frontend adoption and broader hosts remain open.

Disposable composition with #2415 now passes actual recovery grants and committed
block/warn/continue/timeout history through the immutable typed Rust reader at
25f7e699de516c08dd041f8439554858f649f8ef. This proves read adoption only;
standalone execute/cancel remains native HTTP proof. Explicit null declaration
options refuse before launch rather than silently choosing omitted defaults.
Implicit restart doctor semantics remain open under #2440. No empty or invented
restart doctor history rows are accepted as proof of that follow-up.


## Pending dependency composition

Disposable signed composition f9d5c45062d47123b0d20b09563d4784a7787bcf combines
standalone doctor, #2415, #2300 and the agreed #2425 initializer. Its real pinned
Broker proof refuses offline admission without effects/generation writes, then
interrupts the real Broker after one observed process and before continuation.
The terminal failed/blocked record reports one completed/timed-out step and
replays unchanged after Broker restart without another process. Dedicated
`doctor-broker.mjs` requires the dependency's trusted fixture hooks; this is
composition evidence, not an integrated issue-branch claim. Both linked-journal
refusal tests pass with admission before doctor recovery. The actual previous
reader at develop 556058342d112866a3d0154f00b8bfd3f6a742e5 also preserves completed
and unresolved doctor custody across real stop/write/reopen operations. Final
branch integration, hosted gates and postmerge qualification remain pending.

Develop #2425 J1 is now integrated. Its retained reader admission runs before
`recover_doctors`; doctor authorization and Operations/Scheduled reader state are
carried into the actor without a second open. A controlled refusing admission
callback leaves a real prepared doctor claim and the entire state file unchanged
with zero process effects; a later admitted reopen records unknown custody and
still launches nothing. This complements the separate actual malformed operator/
workflow journal gateway tests, rather than claiming the controlled callback is
a real journal parser. Broker and fleet integration remain disposable until their
own protected landings; implicit lifecycle doctor authority remains #2440.

The actual consuming Doctor Client is now exercised from signed public TUI
source e0305ec529a06b8e885da06928d4dcb6ffc88ac9, immutable binary SHA256
`a1a1ecd9934da411f2f63d1e81648c701e7f7bc5c01a860e09c866d8891639d6`.
The default generated proof requires this client separately from the recovery
reader and binds a dedicated successful program case. It consumes exact preview/
execute and rereads the original receipt root; the controller independently sees
one program invocation and its committed doctor claim. The Client still reports
its effects as independently unverified and history as uncorrelated; neither is
rewritten into an invented history-operation relation. Default cancellation is
false and no frontend UI or implicit restart adoption is claimed. This passes
against the retained immutable af487f27 dependency composition; final protected
branch integration remains pending.
