# SPEC-2340 — Owned command actions and terminal HTTP

Active Development · #2340 child of #2278, related #2280 · SPEC-2202 R5.

## OWN-1 · Scoped preparation and ownership

Preserve SPEC-2278 EXEC-1..3 / PAY-1..2. Only the reviewed pinned native service
executable and validated literal subcommands may execute. The Core supervisor
owns each bounded OwnedTask across request disconnects; no network future owns
its custody handle. Revalidate current inventory, definition, state, payload
policy and command pin immediately before dispatch after authorization.
Keep params/payload private and distinct; treat source/actor IDs as metadata.
Retain confirmation and typed trusted Manual/Schedule origin. No Broker materialization.

## TERM-1 · Definite response and responsiveness

Preserve reference synchronous terminal POST command responses: do not project
pending admission as successful completion. Keep response senders pending while
the actor serves other requests/ticks. Only confirmed OwnedTask terminal outcomes
may supply observed PID/exit code, Exited/TimedOut/Cancelled classifications and
safe result metadata. Launch/protocol/cleanup ambiguity stays unavailable/uncertain;
never match strings, synthesize exit codes or release private output as public text.
Use existing RESP-2 closed safe command/log projections; declare unsupported clients.

Native limits are four active command owners globally, one active command per
service, sixteen held HTTP terminal responses and 128 durable records globally.
Capacity is checked before materialization or process effects; exhaustion refuses
admission. Reference history retains the last 100 rows per service instead; native
automatic eviction/reset is unsupported. Legacy command statuses stay succeeded,
failed or timeout; confirmed cancellation is failed plus nativeCompletion=cancelled.
Private params/payload values, command text, signal and physical log locations are
not projected; nullable safe log references and explicit provenance identify these
limits. Pending/uncertain status is exposed only by the explicit native run-status
contract; legacy command POST never returns successful pending admission.

## REC-1 · Durable identity, denial and cancellation

Persist admission/claim identity before process effects; retain task ownership
until final cleanup. Bind replay to authenticated owner/workspace/current action
and input identity. A recovered uncertain claim cannot execute again. Cancellation
is nonblocking and does not become terminal before authoritative descendant
teardown and pipe EOF. Bound task/response/record capacity and fail closed on
uncertain storage, custody, source drift or unsupported declarations.

## SEQ-1 · Bounded dependency integration

#2309 owns the process primitive. #2278 owns preparation and #2280 request/response
contracts. Develop isolated consumer modules/fixtures while CI progresses;
canonical shared gateway wiring remains after #2251 and typed process landing.
Workflow command leaves stay explicitly unsupported until a separate reviewed
cooperative pending/poll/cancel engine slice can await the real terminal outcome.
Keep explicit versioned workflow admission separate from legacy terminal routes.
Handler/provider/interpreter/commandline cases remain in #2278.

## PROOF-1 · Automated actual effects

Generated pinned native fixtures prove terminal success, nonzero exit, timeout,
cancellation, descendant teardown/EOF, private output, independent params/payload,
current-definition revocation, bounded capacity and actor responsiveness. Exercise
actual authenticated HTTP compatibility, disconnected-client custody, identity
replay/reopen refusal after ambiguous claim, unsupported/denied inputs and
unchanged supported consumers. Preserve lifecycle/guarded SDK/workflow gates.
Linux/Windows applicable proof, distinct review, normal exact-head eligible merge,
postmerge verification and clean closure are required. No live state, release or
deployment authority is implied.

## Journal and endpoints

A first admission co-commits a versioned command journal and a digest in
Saved.actionsEpoch. Older strict readers must reject that lifecycle document.
Rows contain the owner-scoped run identifier, service/action, private binding
digest and observed outcome only. Validate the journal before any startup
effects. A claim without a terminal record is uncertain after owner loss.
Require the same stopped custody markers as ordinary services on reopen.
Do not permit another effect from an uncertain claim.

Accept command POSTs on the existing service action runs route with an
authenticated administrator, explicit idempotency key, manual provenance
and the current action permission/confirmation checks. Preserve the separate
workflow contract. Expose redacted explicit native status and cancellation
at GET /api/native/command-runs/{runId} and POST on its /cancel suffix.
Require the same owner and a confirmed cancellation. No pending result may
be represented as successful legacy command completion. The dispatch path
must not copy input bodies or action environment into policy worker frames.

The fixed selector by-key on both status and cancellation resolves the
authenticated caller's original Idempotency-Key header so a disconnected
caller can recover the run ID. Without that header this selector is refused.

Each claimed or uncertain row reserves a global command slot, even without
a live controller. Drain remaining services on shutdown and report unresolved
custody as an error. Never infer confirmed cleanup from an empty live map.
