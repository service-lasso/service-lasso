# Restart-bound Doctor authority (#2440)

Active Development design under #2416, #2415, #2300, #2425 and #2379.
This specification proposes a bounded first slice for distinct coordinator review
before implementation. Standalone Doctor success grants no restart authority.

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
