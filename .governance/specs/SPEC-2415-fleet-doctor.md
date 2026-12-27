# Native fleet and recovery read contracts (#2415)

Development under #2379, #2207, #2248, #2155, #2157 and TUI #374.
SPEC-2202 R5–R7. The coordinator authorized all four runtime actions and their
operator bridge, with shared operations/route edits sequenced at integration.

## Authoritative contracts

Use actual TypeScript `operator-v2-fleet.ts` and server routes, actual Go
`internal/api/operator_fleet.go`, and the TUI #374 request inventory. Successful
responses use the closed service-lasso-operator.v2 envelope. Native supervisor
custody and generated local proofs remain distinct from full client adoption.

## Requirements

- FLEET1: Serve GET `/api/operator/v2/runtime/availability`, preserving the old
  ordered two-action shape without startup and extended four-action shape with
  actual startup.autostart. Return actual native generation/model epoch and a
  context-bound runtime revision. Validate the exact query. Availability and
  nullable grants must reflect role, actual native preflight and source state;
  no grant may be synthesized from an action label or rendered row.
- FLEET2: Bridge runtime_start_all, runtime_stop_all, runtime_reload and
  runtime_set_autostart through the existing native operation owner. Preserve
  ordered actual targets, action authority, typed autostart input only for its
  action, exact confirmation, actor/credential/context binding and expiry.
  Runtime preview/execute use their exact request shapes and runtime scope,
  without serviceId/definitionRevision. Persist durable operation results and
  project their real confirmed targets. Changed source/startup/context refuses
  dispatch; replay never substitutes a plan or repeats an effect.
- FLEET3: Serve GET `/api/operator/v2/services/{id}/recovery` with actual bounded
  redacted native history, strict pagination and service/definition/generation/
  epoch binding. Doctor metadata declares the exact operator/read+logs+life-cycle
  scopes and binding requirements, but remains unavailable with a null grant
  while no native executor exists. #2416 owns doctor execution and its later
  qualification. No recovery command, raw output or private path is exposed.
- FLEET4: Prove populated, stopped, degraded/unprepared, unavailable and denied
  states against the unchanged reference, a real native HTTP supervisor and the
  actual Rust client. Exercise all four actual runtime actions, expiry/context
  and wrong-role/no-effect denials, durable replay/reopen and source postconditions.
  Keep unsupported doctor execution, unfinished clients and unrun backends open.

## Delivery boundaries

Own dedicated `rust/api/src/fleet*.rs` and corresponding proofs. Coordinate
shared gateway, operator route and operation projection changes with the
coordinator; preserve #2380 receipt/controller proof and all existing guarded
tests. Use an isolated build target and no writes through shared dist or
node_modules. No live migration, privileged host operation, release or deployment.

No implementation or passing qualification is claimed at the spec-first head.

## Implementation checkpoint

The dedicated fleet modules now compile with five focused contract tests and
strict API all-target Clippy. They retain the old/extended availability shapes,
redact recovery summaries and bind bounded frozen pages to actor/service/source.
Runtime HTTP delegates to the existing durable operation owner without changing
its persisted schema; public reload targets use shutdown order while native
approval retains its start order. Request bodies remain in the supervisor;
the policy child receives only validated action shape and bounded public source.

Native missing startup state remains opt-in false; reference missing state is
true. This slice reports actual native policy and does not change the default.
Differential proof must compare explicitly prepared settings and retain that
existing default difference.

The generated real native HTTP proof now passes with unchanged TypeScript
availability/startup and ordered previews/effects for all four runtime actions.
Initial empty recovery and doctor metadata compare exactly. Native populated
restart history pages are read through the actual Rust client at signed TUI
25f7e699de516c08dd041f8439554858f649f8ef, using an immutable SHA-256-pinned
probe. Wrong phrase, role, stale source, separate authenticated sessions and
session revocation refuse effects or peer operation reads. Durable replay after
owner reopen returns the committed result without restarting a stopped target.
The native response privacy assertions remain strict; the historical reference
legacy lifecycle response is outside that privacy comparison.

The actual expired-plan test refuses execution without changing startup,
generation or committed operations. An uninstalled generated artifact makes
fleet start unavailable with null binding and refuses preview without downloads
or process effects. A malformed persisted startup source yields 503 without a
grant or effect. A declared enabled doctor uses the real `steps` declaration;
its metadata matches the reference while native availability remains explicitly
source_unavailable/null (#2416), whereas the reference executor is available.
Linux CI builds the actual client from the pinned signed TUI source in a separate
target, hashes that owned executable, and runs the complete combined proof.

The populated differential exposes a specific missing executor contract: each
reference manual restart records an empty successful doctor event, while native
history contains only the actual restart. The two actual restart rows compare
after independently validating timestamps; the two additional reference doctor
rows are asserted as absent, never synthesized. Full recovery-history parity
therefore remains dependent on #2416. Final integrated CI/review, broader degraded
history, TUI controller adoption and backend qualification remain open.

## Actual Go preview compatibility correction

The initial proof exercised typed Rust reads and native/reference effects, not
unchanged Go preview admission. An actual Go client then rejected inherited
`confirm service-runtime_start_all` phrases. Fleet now stores and publishes the
canonical `confirm <action with hyphens> <32 lowercase hex>` phrase; execute uses
that same private plan. An immutable read-only Go overlay invokes the actual
unchanged client for all four action previews; each passes, alongside real
native effects/replay and the pinned Rust reader. The Go API source equals
reference 0c19a154d592e235d432271ffa4e1c1203ffefa6; probe SHA256 is
`e743657668fdf2068eee938a6166ee9240d97de0a91f79e0f2e3dc5e3728d38a`.
This is preview admission, not Go or Rust frontend execution adoption.

The unchanged Go contract also requires nonempty start/stop/reload preview
 targets. Empty reload is therefore unavailable (`no_mutation_required`, null
binding, preview refusal) without effects or generation writes. The actual
TypeScript reference advertises an empty reload plan; acceptance preserves and
reports this disagreement rather than inventing a target or changing the Go
validator. Implicit restart doctor events remain tracked under #2440.

The Linux contract acceptance workflow now builds and exports the same pinned
actual Rust probe before run.py; previously only the API workflow supplied it.
No native-only fallback replaces the required typed-reader proof.

The default actual-client lane now pins signed public TUI source
21a83223dbbe294a5f7acc42b4e734b4903c233e and immutable probe SHA256
`3e98dc193a66ea74585b171ee677d2b91097703244e1226966a7fa8e968d8422`.
After the independent reference/history/replay checks, that real Rust Client
executes start, reload, autostart on/off and stop with an empty PATH. It reads
same-root receipts, refuses Observer selection and empty reload, and verifies
observable running/startup scalars separately; reload's scalar postcondition is
explicitly unverified. Actual unchanged Go previews still pass for all four.
Both Linux CI workflows obtain the exact public source and build it separately.
This is typed Client API execution evidence, not a frontend UI adoption claim.
