# SPEC-2066 — Operator v2 fleet and recovery

Status Active. Development. Core parity plan #2066 and TUI #191.

## Contract

FR-1. GET `/api/operator/v2/runtime/availability` reads real start-all and stop-all
preflights under the existing administrator and `service-lasso:runtime:admin`
authority. Return `runtimeRevision`, `generation`, `modelEpoch`, `capabilities`,
`mutationBindings` and `availability`. Each binding names its exact action and
revision or a typed blocker. No service ID represents the runtime.

FR-2. POST `/api/operator/v2/runtime/preview` accepts exactly `actionId` and
`expectedRevision` for `runtime_start_all`, `runtime_stop_all` and
`runtime_reload`, and additionally `autostart` for `runtime_set_autostart`. Return
`scope: runtime`, plan/revision/generation/epoch, ordered real targets, finite
public effects, expiry and server confirmation. POST `/runtime/execute` accepts
exactly `actionId`, `planId`, `expectedRevision`, `idempotencyKey`,
`confirmationId` and `confirmationResponse`. Require the original action, plan,
actor/client, complete definition/executable/graph/allocation/generation context
and confirmation. Reuse the guarded facade and durable operation owner. Inspect
and cancel through existing operation routes. Runtime operation readback has
`scope: runtime` and `targets`, with no `serviceId`. Service operation DTOs retain
their existing shape. Fleet and doctor cancellation remain unsupported because
subprocess cancellation is not safely implemented.

FR-3. Fleet startup and reverse shutdown use the existing dependency planner and
application facade. Providers are prepared according to their existing role.
A changed target or execution input refuses a pending confirmation. Exact retry
returns the same durable operation without executing again. Durable completion
and post-reconnect readback report actual outcomes, including failure/unknown.

FR-4. GET `/api/operator/v2/services/:id/recovery` returns an actual bounded history
page and doctor capability/revision under diagnostic authority. History discloses
only kind, timestamp, status, phase, step counts and bounded finite summaries.
It never discloses command, stdout/stderr, credentials or host paths. Source
corruption produces source_unavailable. `service_recovery_doctor` uses the existing
service preview/execute routes, operator lifecycle-write authority plus explicit
confirmation, exact doctor executable binding and the durable operation owner.
Run only declared enabled doctor steps. Persist existing recovery history and
verify readback. Existing restart preflight continues to enforce doctor safety.

FR-5. Restart-all is two separately previewed/confirmed operations. The second
operation must use a new live preview. There is no implicit compound restart or
automatic second mutation against a changed fleet.

FR-6. Runtime scope also exposes guarded `runtime_reload` and
`runtime_set_autostart` actions. The released default availability response keeps
exactly the two start/stop capabilities and no startup field; extended actions
and `startup: { autostart }` are returned only for the explicit
`?actions=extended` opt-in so released strict TUI decoders stay compatible.
`runtime_reload` reuses the v1 reload orchestration, `service:reload` permission,
operator lifecycle-write guarded authority and required confirmation, with effect
`reload_runtime`. `runtime_set_autostart` reuses the v1 startup-settings writer,
the `service:configure` permission and required confirmation. Its preview binds
the absolute autostart boolean with effects `enable_autostart` or
`disable_autostart`; execute reads that value only from the guarded confirmation
plan and rejects `autostart` in the execute body. Both actions write the v1 audit
events, use durable operations and remain readable through the operation route.

## Verification

Unit proof covers closed inputs, finite DTOs, redaction, stable revision context
and runtime-operation readback. Real Core HTTP proof starts two owned dependent
daemons, verifies start/stop order and actual process state, missing/incorrect
confirmation, denied profile/scope, stale definition/executable and exact retry.
Run an actual manifest-owned doctor, verify durable operation and redacted persisted
history after Core restart. Preserve earlier guarded, lifecycle, projection and
operation regression gates. Run `npm run test:v2` and v2 product E2E. TUI integration
and Q4 documentation are owned by the subsequent TUI #191 PR.
