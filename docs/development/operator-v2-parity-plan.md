---
unlisted: true
---

# Operator v2 parity and GA follow-up plan

Governed plan for issue [#2066](https://github.com/service-lasso/service-lasso/issues/2066).
Written 2026-12-05 (Australia/Melbourne) after the TUI/CLI/Core GA review.
Current comparison: [service-lasso-tui `docs/parity-matrix.md`](https://github.com/service-lasso/service-lasso-tui/blob/develop/docs/parity-matrix.md)
(TUI `2026.12.5-f1e17ad`, CLI `2026.12.5-dff18f1`, Core `2026.12.5-1f8a6d0`).

A paste-ready prompt for a fresh coding-agent session lives beside this file:
[`operator-v2-parity-session-prompt.md`](operator-v2-parity-session-prompt.md).
A box copy is also at `/workspace/service-lasso-test-plan/SL-15-session-prompt.md`.

Tick the checkboxes in this file (follow-up PR on the same issue, or a small
docs commit on the implementing branch) as each phase lands. Do not invent a
new process; follow VibeGov below.

## Goal

Make operator/v2 tell the truth, bring the TUI and CLI up to that contract,
close the known GA limitations, and publish new GA releases of Core, TUI and
CLI.

## Rules (every phase)

- Branch off current `develop` with a typed prefix: `feature/<issue>-…`,
  `fix/<issue>-…`, `docs/<issue>-…`, or `chore/<issue>-…`. Never branch from
  `main` or from another working branch.
- Open the PR against `develop`. Squash-merge only when required checks are
  green. Never force-push and never use an admin bypass.
- One issue per implementation PR. Reuse the child issues listed here; do not
  open duplicates. This issue (#2066) owns the plan document itself.
- Act as the owner: remove self-imposed gates, disabled workflows and
  deliberate throws in our own code that block a release, and ship. Do not
  stop to report blockers or ask for decisions that this plan already makes.
- Still respected: no force-push, no history rewrites, no `--admin` bypass of
  branch protection.
- Promotion to `main` and GitHub Releases happen only in Phase 6, except that
  a Core-only mid-plan release is allowed after Phases 1–2 if a release-verify
  fix (#2064) needs to be proven on `main` before client work continues.
- Core `release` environment approval is done as wildone via the
  `pending_deployments` API, the same way as the 2026.12.4 GA.

## Decision log (already made)

1. **Populate, do not un-advertise.** Discovery already advertises `graph`,
   `variables`, `endpoints`, `health_history`, `inbox`, `queue` and `audit`.
   Fill those projections from the existing v1 sources. Do not remove them
   from discovery to "fix" #2065.
2. **Closed v2 DTOs, no secret leakage.** Project into the shapes the TUI
   already validates (`internal/api/operator_types.go`). Variable *values*
   that are secrets, broker-backed or otherwise sensitive must never appear in
   v2; use `resolution` (`set` / `unset` / `masked`) only. Inbox, queue and
   audit stay metadata-only, as their v1 docs already require.
3. **v1 lifecycle confirmation.** `POST /api/services/:id/start` and
   `/install` currently succeed on loopback without `confirm: true` because
   `src/runtime/permissions/lifecycle.ts` marks them `sensitive: false`.
   `stop`, `restart` and `reload` already require confirmation. Mark
   `install`, `config` and `start` sensitive as well, so every v1 lifecycle
   POST needs `confirm: true`. Keep the routes: Service Admin still uses
   them. operator/v2 remains the durable contract for the TUI and CLI.
4. **#2038 macOS native-helper suites.** These are Linux/Windows qualification
   evidence. Gate them to `linux` and `win32` with an explicit reason in the
   runner. Do not build a darwin native helper in this plan.
5. **#2039 macOS 503s.** Fix real interference (suite isolation, shared
   `services/` state, startup readiness). Do not skip the tests.
6. **#2040.** Add a full `npm test` (`scripts/run-tests-isolated.mjs`) job on
   Linux, required on PRs to `develop`. pwsh must be on the path the script
   expects.
7. **Phase 5 is follow-on.** Themes, Admin-only screens, fleet actions,
   terminal attach, Secrets Broker and catalog do not block the Phase 6
   releases.

## Phase 0 — this plan

- [x] Issue #2066.
- [x] `docs/development/operator-v2-parity-plan.md` and the session prompt
      on `develop` (this PR).
- [x] Row in `docs/documentation-map.md` (unlisted implementation plan).

**Repos / issues:** Core #2066.
**Release:** none.

## Phase 1 — Core #2065: make operator/v2 serve real data

**Why first:** the TUI already has views for these journeys
(`operatorViews` in `service-lasso-tui/internal/app/operator_reducer.go`).
They can only show "empty" until Core fills the pages. CLI #93 should not
ship commands that wrap empty stubs.

Wire the existing handlers in `src/server/index.ts` (today they call
`buildOperatorV2EmptyPage()`, and `services/{id}/meta` always returns
`favorite: false`) to projectors in `src/server/operator-v2.ts`. Keep the
v2 envelope, paging (`snapshotId`, `sourceRevision`, `rows`, `nextCursor`,
`expiresAt`, `truncated`) and permission checks already used by discovery.

Also do #1974 in this phase (small, same availability file): project
`insufficient_profile` as `permission_denied`, not `dependency_blocked`.

### 1.1 Graph — `GET /api/operator/v2/graph`

| | |
|---|---|
| Source today | `GET /api/dependencies` via `loadRuntimeModel().graph` / `src/runtime/manager/DependencyGraph.js`. Documented in `docs/reference/dependency-graph-api.md`. Detail already accepts `dependencies[]` on the service DTO (`fromServiceId`, `toServiceId`, `kind`, `state`) but the graph page is a stub (`buildOperatorV2GraphPage = buildOperatorV2EmptyPage`). |
| API shape | `OperatorV2Page<OperatorGraphGroup>`. Each row is a group: `node` (`serviceId`, `role`, `presence`, `availability`) plus a bounded `edges` window (`fromServiceId`, `toServiceId`, `kind`, `state`, `edgeOffset`, `edgeTotal`, `complete`). Match TUI `OperatorGraphGroup` in `internal/api/operator_types.go` and `operator_graph.go` (page size 10). |
| Tests | Unit: fixture graph with a missing dependency and a cycle-free multi-edge node, in `tests/operator-v2-routes.test.js` / a new `tests/operator-v2-projections.test.js`. Real Core: at least one group with `presence: "present"` and a declared edge in `npm run test:v2` and in `.github/workflows/v2-product-e2e.yml` (`scripts/run-v2-e2e.mjs`). |
| Docs | `docs/operator-v2-coverage.md` row for graph; point at the v1 graph doc. |

- [x] Projector and route.
- [x] Unit + v2 product E2E.
- [x] Coverage doc.

### 1.2 Variables — `GET /api/operator/v2/services/{id}/variables`

| | |
|---|---|
| Source today | `GET /api/variables`, `GET /api/services/:id/variables`, `GET /api/globalenv` (`src/server/routes/variables.ts`). Scopes already used by the TUI: `all`, `manifest`, `global`, `runtime`, `derived`. |
| API shape | `OperatorV2Page<OperatorVariable>`: `name`, `scope`, `resolution`. **Never return values.** Secret, broker and otherwise sensitive names are `resolution: "masked"`. Page size 25, `scope` query as the TUI sends. |
| Tests | Unit: mixed manifest/global/secret set. Assert no secret substring in the raw body. Real Core: a known manifest variable is `set` and a missing one is absent or `unset`. |
| Docs | Coverage doc; one sentence in `docs/reference` if a variables contract page exists, otherwise a short subsection here is enough. |

- [x] Projector, secret-safe, route.
- [x] Unit + v2 product E2E (including a leak assertion).
- [x] Coverage doc.

### 1.3 Endpoints — `GET /api/operator/v2/services/{id}/endpoints`

| | |
|---|---|
| Source today | `GET /api/network`, `GET /api/services/:id/network` (`src/server/routes/network.ts`) and the manifest `endpoints[]` contract (`docs/reference/endpoints-contract.md`). |
| API shape | `OperatorV2Page<OperatorEndpoint>`: `label`, `protocol`, `port`, `availability`. Port may be `null` when unallocated. Availability reflects whether the endpoint is bound in the current generation. |
| Tests | Unit: allocated HTTP port vs unallocated. Real Core: a running fixture service exposes at least one row with a numeric port. |
| Docs | Coverage doc; link the endpoints contract. |

- [x] Projector and route.
- [x] Unit + v2 product E2E.
- [x] Coverage doc.

### 1.4 Health history — `GET /api/operator/v2/services/{id}/health-history`

| | |
|---|---|
| Source today | `<service-root>/.state/health.json` via `readServiceHealthHistory` (`src/runtime/health/history.ts`). v1: `GET /api/services/:id/health` and `/health/history`. Documented in `docs/reference/service-health-history.md`. Related: #1973 (uptime/restart/samples already have `stack-runtime` and `health-check-samples`; this slice is the transition history). |
| API shape | `OperatorV2Page<OperatorHistoryRow>` with `kind: "health"`, `status` `healthy`/`unhealthy`, `phase: "observed"`, `outcome` equal to status, `startedAt`/`endedAt` from `at`/`updatedAt`, bounded summary. Filter query `status` as the TUI sends. Newest first, same 50-cap as the state file unless a cursor page is smaller. |
| Tests | Unit: append two transitions (healthy → unhealthy) and read them back. Real Core: a fixture that records at least one transition. |
| Docs | Coverage doc; one line in the health-history reference that v2 is a projection of the same file. |

- [x] Projector and route.
- [x] Unit + v2 product E2E.
- [x] Coverage doc.

### 1.5 History — `GET /api/operator/v2/services/{id}/history`

| | |
|---|---|
| Source today | Durable operator/v2 operations for this service, setup-step outcomes, update-check/install records, plus start-trace (`GET /api/services/:id/start-trace`) and recovery history (`readServiceRecoveryHistory`) where they exist. There is no single v1 `/history` route; this page is the merge. |
| API shape | `OperatorV2Page<OperatorHistoryRow>`: `rowId`, `serviceId`, `kind` (`lifecycle`, `setup`, `action`, `update`), `status`, `phase`, `outcome`, `startedAt`, `endedAt`, `summary`. Filter query `filter=lifecycle\|setup\|action\|update` as the TUI sends (`internal/api/operator_pages.go`). |
| Tests | Unit: one of each kind, filter hides the others. Real Core: after a confirmed start, a `lifecycle` row exists and matches the operation readback. |
| Docs | Coverage doc. |

- [x] Projector and route.
- [x] Unit + v2 product E2E.
- [x] Coverage doc.

### 1.6 Inbox — `GET /api/operator/v2/inbox`

| | |
|---|---|
| Source today | Workspace inbox under `.state`, `readOperatorInbox` / `listOperatorInboxItems`. v1: `GET /api/operator/inbox` with `filter`, `limit`, `cursor`. Documented in `docs/reference/operator-inbox.md`. Core #1544 remains the remote-CLI contract review; this slice only projects the existing store. |
| API shape | `OperatorV2Page<OperatorInboxRow>`: `rowId`, `serviceId`, `kind`, `source`, `severity`, `status`, `visibility`, `createdAt`, `summary`, `capabilityIds`. Map v1 `type` → `kind`, `state` → `status`. No `details` payload, no secrets. Mutations (read/hide) stay on the v1 routes until a later v2 write contract; this phase is read-only. Also fill `inboxUnread` on the v2 service DTO (today it is always `null`). |
| Tests | Unit: seed two items, one hidden; default page is visible only. Real Core: an induced lifecycle failure produces a visible row (v1 already emits these). |
| Docs | Coverage doc; one line in the inbox reference. |

- [x] Projector and route; `inboxUnread` on services.
- [x] Unit + v2 product E2E.
- [x] Coverage doc.

### 1.7 Queue — `GET /api/operator/v2/queue`

| | |
|---|---|
| Source today | `.state/operator-actions.json`, v1 `GET /api/operator/actions`. Documented in `docs/reference/operator-action-queue.md`. |
| API shape | `OperatorV2Page<OperatorQueueRow>`: `rowId`, `serviceId`, `kind`, `status`, `severity`, `createdAt`, `summary`, `planId`. Metadata only. Fill `queuePending` on the v2 service DTO (today `null`). Mutations stay on v1 for this phase. |
| Tests | Unit: seed an open item, assert it appears; acknowledged items follow the existing v1 default. Real Core: at least the empty-page header is a real snapshot (and a row when the fixture records one). |
| Docs | Coverage doc; one line in the queue reference. |

- [x] Projector and route; `queuePending` on services.
- [x] Unit + v2 product E2E.
- [x] Coverage doc.

### 1.8 Audit — `GET /api/operator/v2/audit`

| | |
|---|---|
| Source today | Runtime and per-service audit jsonl (`<workspace>/.service-lasso/audit/runtime/YYYY-MM-DD.jsonl`, `<service>/.state/audit/events.jsonl`). v1 `GET /api/audit` with service/actor/action/outcome/source/time/query/limit/cursor. Documented in `docs/reference/audit.md`. Permission: `service:audit` / `service-lasso:audit:read` (already on the discovery capability). |
| API shape | `OperatorV2Page<OperatorAuditRow>`: `rowId`, `serviceId`, `actor`, `action`, `status` (from outcome), `time`, `summary`, `integrity`. Metadata only; never copy request bodies. |
| Tests | Unit: append one success and one failure, filter by action. Real Core: a confirmed lifecycle execute produces a row. Denied reads return the v2 error envelope, not an empty page. |
| Docs | Coverage doc; one line in the audit reference. |

- [x] Projector and route.
- [x] Unit + v2 product E2E, including a permission denial.
- [x] Coverage doc.

### 1.9 Meta — `GET` and `PATCH /api/operator/v2/services/{id}/meta`

| | |
|---|---|
| Source today | `src/runtime/state/meta.ts` (`favorite`, `dependencyGraphPosition`), already used by v1 `GET /api/services/meta` and `PATCH /api/services/:id/meta`. The v2 GET ignores this store. The TUI already sends `PATCH` with `expectedRevision`, `favorite` and `position` (`OperatorPatchMeta`). |
| API shape | GET returns the persisted record and a real `sourceRevision`. PATCH is compare-and-swap on `expectedRevision`; omission of `favorite` or `position` leaves the other field; explicit `null` position resets layout; respond with a fresh GET. Add `service_meta_patch` to discovery when writes are live. |
| Tests | Unit: patch favorite, omit position, stale revision → 409. Real Core: TUI-shaped PATCH then GET. |
| Docs | Coverage doc; `docs/operator-metadata.md` in the TUI repo can stay as-is until Phase 4. |

- [x] GET from the store; PATCH CAS.
- [x] Unit + v2 product E2E.
- [x] Coverage doc.

### 1.10 Docs and close-out

`docs/operator-v2-coverage.md` still says logs and form journeys are not
advertised. After 1.1–1.9 it must list every advertised journey as
implemented, with the test columns filled. Discovery
`supportedJourneys` stays in sync with reality.

- [x] Coverage doc rewritten.
- [x] #1974 permission mapping + test.
- [x] Close #2065 and #1974 after their exact merge-head hosted E2E runs
      pass ([#2065](https://github.com/service-lasso/service-lasso/actions/runs/47526860063),
      [#1974](https://github.com/service-lasso/service-lasso/actions/runs/47526680080)).

Core [PR #2075](https://github.com/service-lasso/service-lasso/pull/2075) and
[PR #2076](https://github.com/service-lasso/service-lasso/pull/2076) landed.
The exact merged Core `b637eee9491b97f968c0c1d76e572b8a783632ba` passed the
four local cross-client E2E lanes. The hosted merge-head runs passed and
both issues are closed. Clients opt into scoped metadata CAS through
`GET /api/operator/v2/discovery?metadata=cas`; the default response stays
compatible with the already released TUI.

**Repos / issues:** Core #2065 and #1974. Phase 4 consumes the merged services.
**Release:** wait for Phase 6 (or the optional mid-plan Core release in
Phase 2).

## Phase 2 — Core GA hardening

Can start in parallel with Phase 1 on separate issue branches.

### 2.1 #2064 — authenticated GitHub downloads in release-verify

`scripts/release-verify.mjs` already consumes
`SERVICE_LASSO_RELEASE_METADATA_TOKEN` and passes it to `stageOperatorTools`.
`acquireBundledServices` → `installService` → `src/runtime/setup/acquire.ts`
`githubHeaders()` only reads `GITHUB_TOKEN` / `GH_TOKEN`, so bundled service
metadata is fetched anonymously and hits the 60 req/h rate limit (GA attempt 1
failed with `github_release_metadata_rate_limited`).

- [x] Thread `releaseMetadataToken` into bundled service acquisition.
- [x] Keep and extend the token-projection tests in
      `tests/operator-tool-packaging.test.js`. Do not log or assert the token.
- [x] Close #2064 when the tests pass.

Evidence: [Core PR #2069](https://github.com/service-lasso/service-lasso/pull/2069), with 27 focused tests passing after merge.

### 2.2 #2040 — full-suite CI job

- [x] [Core #2071](https://github.com/service-lasso/service-lasso/pull/2071)
      adds the unfiltered `Linux full npm test` job with a 60-minute timeout
      and PowerShell at the expected path. Ruleset 21891323 requires the job
      on PRs to `develop`. The workflow passed on the
      [initial hosted run](https://github.com/service-lasso/service-lasso/actions/runs/47523489706/job/145684750742).
      The [first exact develop run](https://github.com/service-lasso/service-lasso/actions/runs/47530098384)
      exposed three public GitHub metadata quota failures.
- [x] [Core PR #2085](https://github.com/service-lasso/service-lasso/pull/2085)
      fixes the three quota failures using scoped metadata requests. The
      [required full Linux suite](https://github.com/service-lasso/service-lasso/actions/runs/47538566838)
      passed with 2,741 passes, 92 existing skips, and zero failures. The three
      affected tests passed again on exact merged Core `dbbbf868`. The
      [merged full suite](https://github.com/service-lasso/service-lasso/actions/runs/47543923139)
      records the develop verification.
- [x] Close #2040. The exact develop full suite finished with 2,741 passes,
      92 existing skips, and zero failures. [Issue closure and receipts](https://github.com/service-lasso/service-lasso/issues/2040#issuecomment-7442211654).

### 2.3 #2070 — v1 loopback lifecycle confirmation

- [x] Open a concise Core issue, then set `sensitive: true` for `install`,
      `config` and `start` in `src/runtime/permissions/lifecycle.ts`.
- [x] Regression: loopback `POST /api/services/:id/start` and `/install`
      without `confirm: true` return 409 `confirmation_required`, same as
      `/stop` today. With `confirm: true` they still work. Update Service
      Admin only if it does not already send `confirm: true` (it should).
- [x] Mention in `docs/operator-v2-coverage.md` (or the API spine doc) that
      v1 lifecycle POSTs all require confirmation; durable work stays on v2.
  [Core PR #2074](https://github.com/service-lasso/service-lasso/pull/2074)
  and the [postmerge proof](https://github.com/service-lasso/service-lasso/issues/2070#issuecomment-7438646597)
  cover the v1 callers and the pinned Service Admin confirmation contract.

### 2.4 #2038 and #2039 — macOS suites

- [x] #2038: skip or gate `private-first-custody-v3`,
      `packaged-admin-lifecycle-first-custody-execution` and
      `hard-crash-fixture-custody` on darwin with a written reason (Linux and
      Windows still run). Close #2038.
  [Core PR #2068](https://github.com/service-lasso/service-lasso/pull/2068) covers platform selection; the actual Mac full run belongs to #2039.
- [x] #2039: [Core PR #2073](https://github.com/service-lasso/service-lasso/pull/2073)
      fixed the setup/log fixtures to use their owned workspace on macOS.
      The [exact merged Intel macOS full suite](https://github.com/service-lasso/service-lasso/actions/runs/47529008847/job/145701809355)
      ran all affected assertions and finished with 2,295 passes, 146 existing
      skips and zero failures. #2039 is closed.

**Repos / issues:** Core #2064, #2040, #2038, #2039, plus the new
confirmation issue.
**Release:** optional Core promotion after 2.1 if we want the rate-limit fix
on `main` early; otherwise Phase 6.

## Phase 3 — TUI honesty and test coverage (no Core data dependency)

Can start in parallel with Phases 1–2.

- [x] **#183** `--version`: print `<release> <commit>`, exit 0, no Core, no
      TTY. Stamp via `-ldflags` in both release workflows; `go run` prints
      `dev`. Test the flag and the CI smoke.
  [TUI PR #194](https://github.com/service-lasso/service-lasso-tui/pull/194)
  landed with exact postmerge source and stamped command proofs.
- [x] **#184** `?` help overlay (Esc closes) and remove or retarget the
      sidebar placeholders (Security, Settings, Help Center, Runtime,
      Installed). Reducer test and a terminal E2E step that presses `?`.
  [TUI PR #195](https://github.com/service-lasso/service-lasso-tui/pull/195)
  landed with terminal proof and exact postmerge checks.
- [x] **#186** [TUI PR #197](https://github.com/service-lasso/service-lasso-tui/pull/197)
      covers confirmed cancellation, too-late readback, and unavailable
      cancellation with no request. Exact merged terminal proof and the
      [hosted ordinary suite](https://github.com/service-lasso/service-lasso-tui/actions/runs/47530002984)
      passed. #186 is closed.
- [x] **#187** [TUI PR #196](https://github.com/service-lasso/service-lasso-tui/pull/196)
      bounded ConPTY startup waits and documented the platform prerequisites.
      [Ten frozen Windows observations and the exact develop replay](https://github.com/service-lasso/service-lasso-tui/issues/187#issuecomment-7439825726)
      passed on the first attempt. #187 is closed.

**Repos / issues:** TUI #183, #184, #186, #187 (parent #159).
**Release:** Phase 6.

## Phase 4 — Client consumption of the filled contract

Depends on Phase 1 being on Core `develop` (pin the Core revision the E2E
and CLI harnesses use).

- [x] **TUI, against real data:** [TUI PR #198](https://github.com/service-lasso/service-lasso-tui/pull/198)
      landed the eight live projection screens and the updated parity matrix.
      Exact merged terminal proof against Core `b637eee9` verified one
      favorite PATCH persisted through GET and refresh, and all four
      ordinary E2E modes passed. #159 retains the Phase 5 follow-on scope.
- [x] **#185** [TUI PR #199](https://github.com/service-lasso/service-lasso-tui/pull/199)
      provides `Ctrl+K` and `:` for view and service navigation. Reducer
      tests cover the confirmation boundary. Exact merged terminal E2E passed
      across Linux, Windows ConPTY and macOS.
- [x] **CLI #93** [PR #101](https://github.com/service-lasso/service-lasso-cli/pull/101)
      added the requested v2 reads, `--json`, and closed return validation.
      The exact merged CLI passed the actual Core read contracts.
- [x] **CLI #92** [PR #100](https://github.com/service-lasso/service-lasso-cli/pull/100)
      added bounded `operator execute … --wait [--timeout]` and
      `operator run <id> <action> --confirm [--wait]`. The latter uses
      server-issued values and a literal confirmation flag. The exact merged
      CLI passed both real Core durable acceptance tests.
- [x] **CLI #94** stamps and verifies portable package `--version` in the
      stable workflow. [PR #98](https://github.com/service-lasso/service-lasso-cli/pull/98)
      landed at `8da04fe4dd1799c533838f6e8f940c4a46a97340`. The extracted
      stable-format postmerge smoke reported `2026.12.6-8da04fe` in both
      the package manifest and the CLI. Phase 6 verifies the published tag.
- [x] **CLI #95** [PR #99](https://github.com/service-lasso/service-lasso-cli/pull/99)
      reads the TUI profile JSON with `--profile` and keeps credentials in
      the environment. One profile selected the same live Core in both
      clients. The exact merged CLI passed all 11 [develop CI jobs](https://github.com/service-lasso/service-lasso-cli/actions/runs/47543172378).
- [x] Update the [CLI capability matrix and backlog](https://github.com/service-lasso/service-lasso-cli/pull/102)
      and the [TUI parity matrix](https://github.com/service-lasso/service-lasso-tui/pull/201)
      with verified development behavior and the published baseline.

**Repos / issues:** TUI #185, #159; CLI #92, #93, #94, #95.
**Release:** Phase 6.

## Phase 5 — Follow-on Admin parity (does not block Phase 6)

Do these in the same session only if Phases 1–4 are merged and there is
time. Otherwise leave the issues open and ship Phase 6.

- [x] TUI **#188** themes and high contrast landed in [TUI #209](https://github.com/service-lasso/service-lasso-tui/pull/209)
      (Windows-safe permission and golden checks).
- [x] TUI **#190** Security, MCP, Telemetry, Network, Installed, Routes
      against the source-backed Core v2 projections landed in
      [TUI #206](https://github.com/service-lasso/service-lasso-tui/pull/206) (five screens, accepted as one PR) and
      [TUI #207](https://github.com/service-lasso/service-lasso-tui/pull/207) (Telemetry).
- [x] Core **#1973** Read-only telemetry projection landed in
      [Core #2097](https://github.com/service-lasso/service-lasso/pull/2097). The Core v2 product suite exercises
      `GET /api/operator/v2/telemetry` against the runtime producer with
      diagnostic authorization, redaction and passive dry-run reads.
- [x] TUI **#191** / Core confirmed durable start-all, stop-all and recovery
      landed in [Core #2094](https://github.com/service-lasso/service-lasso/pull/2094)
      and [TUI #204](https://github.com/service-lasso/service-lasso-tui/pull/204).
      Design §13 Q4 resolves restart-all as separately previewed and confirmed
      stop-all and start-all. Exact merged Linux, macOS and Windows ConPTY
      [TUI E2E passed](https://github.com/service-lasso/service-lasso-tui/actions/runs/47764610926).
- [x] TUI **#189** / Core **#1869** terminal attachment landed in
      [Core #2095](https://github.com/service-lasso/service-lasso/pull/2095)
      and [TUI #205](https://github.com/service-lasso/service-lasso-tui/pull/205).
      The v2 contract defaults to read-only, with explicit preview/confirmation
      for input, native resize and retained final output. Real Linux, macOS and
      Windows ConPTY client acceptance passed before the reviewed merge.
- [x] TUI **#192** consumes the Core Phase 4 contracts specified in
      [AC-P192](https://github.com/service-lasso/service-lasso/blob/develop/.governance/specs/operator-v2-selected/ADMIN-SOURCES-AMENDMENT.md).
      `/secrets-broker` pages provider, namespace and ref metadata with service
      references. `/catalog` pages approved packages and current installation
      state. Catalog installs use a checksummed, sensitively confirmed durable
      operation with status and installed readback. `/instances` pages the local
      registry with safe loopback origins and lease status. Core contracts landed
      in [Core #2098](https://github.com/service-lasso/service-lasso/pull/2098); TUI screens and the loopback-only instance picker
      (no credential copying) landed in [TUI #210](https://github.com/service-lasso/service-lasso-tui/pull/210).
- [x] CLI / TUI **#1543** adopt the [Core retain-data removal contract](../operator-v2-coverage.md#durable-service-removal-1543).
      Read per-service availability, preview the detached registration and
      artifacts plus retained data, obtain explicit sensitive confirmation,
      submit the durable operation and verify readback and projection absence.
      Core removal landed in [Core #2099](https://github.com/service-lasso/service-lasso/pull/2099); CLI `service remove` in
      [CLI #107](https://github.com/service-lasso/service-lasso-cli/pull/107); TUI removal and reload in [TUI #211](https://github.com/service-lasso/service-lasso-tui/pull/211).
      Known limitation: Windows returns `platform_unsupported` until
      [Core #2102](https://github.com/service-lasso/service-lasso/issues/2102)
      (removal that preserves folder permissions).
- [x] Core **#2100** durable v2 service reload landed in [Core #2101](https://github.com/service-lasso/service-lasso/pull/2101),
      with the cancel-coordination fix in [Core #2110](https://github.com/service-lasso/service-lasso/pull/2110).

**Repos / issues:** TUI #188–#192; Core #1973, #1869, #1543.
**Release:** a later promotion, not Phase 6.

## Phase 6 — Promote and release

Ship whatever of Phases 1–4 (and 2's optional Core mid-release, if not
already done) is on `develop`. Do not wait for Phase 5.

For **each** of Core, CLI and TUI:

1. Confirm `develop` is green (Core: including the new full-suite job and
   `v2-product-e2e`; TUI: `local-e2e.yml`; CLI: real-Core and SEA smokes).
2. Open a promotion PR `develop` → `main`. If Core's
   `qualify-release` requires an up-to-date head and `main` has moved, use
   the existing pattern: a `release/reconcile-develop-<issue>` branch that
   is `develop` merged with `main` (no force-push), PR that branch to
   `main`. Merge only when required checks are green. Core promotions have
   recently been squash-merged because merge commits were disallowed; follow
   whatever `main` protection currently requires.
3. Run the stable release workflow on `main`:
   - Core: `release-artifact.yml`. Approve the `release` environment as
     wildone via `POST /repos/service-lasso/service-lasso/actions/runs/<id>/pending_deployments`.
   - CLI: `release-main.yml` (Release CLI).
   - TUI: `release-scoped-main.yml` (Publish stable TUI release from main).
4. `gh release edit <tag> --title "… (GA)" --notes-file … --latest` and
   set `prerelease=false`. Notes must list what landed, the remaining Phase 5
   gaps, and (for the TUI) that it is still an early operator TUI until #159
   closes. Verify `SHA256SUMS.txt` against the assets, and `--version` on
   native and portable artifacts.
5. If a Core release-verify rate limit happens, fix forward (#2064 should
   already have landed); do not ship by cancelling the verify step.

- [x] Core GA [`2026.12.5-1f8a6d0`](https://github.com/service-lasso/service-lasso/releases/tag/2026.12.5-1f8a6d0)
      is published and Latest at exact `main` `1f8a6d0638cd74a462edb52b550dcf6003a350f2`. The
      [protected promotion](https://github.com/service-lasso/service-lasso/pull/2086)
      and [stable publication](https://github.com/service-lasso/service-lasso/actions/runs/47560666533)
      passed. Release asset hashes, provenance, lean and bundled version
      output, and the bundled client pins were verified.
- [x] CLI GA [`2026.12.5-dff18f1`](https://github.com/service-lasso/service-lasso-cli/releases/tag/2026.12.5-dff18f1)
      is published and Latest. The native and installed portable `--version`
      outputs match. [Release workflow](https://github.com/service-lasso/service-lasso-cli/actions/runs/47544223859).
- [x] TUI GA [`2026.12.5-f1e17ad`](https://github.com/service-lasso/service-lasso-tui/releases/tag/2026.12.5-f1e17ad)
      is published and Latest. Native `--version` reports the full revision.
      [Release workflow](https://github.com/service-lasso/service-lasso-tui/actions/runs/47544680608).
- [x] The [TUI parity matrix](https://github.com/service-lasso/service-lasso-tui/pull/203),
      [CLI capability matrix](https://github.com/service-lasso/service-lasso-cli/pull/104),
      and this plan record the verified release tags and remaining work.
- [x] Close #2066 with the completed Phase 1–4 receipts and all three verified
      immutable Latest releases. The final plan pull request closes the tracker.

## Post-GA follow-ups (SL-16)

- [x] Packaged Admin first-run acceptance: the pinned harness sent
      `confirm: false` on v1 start, which #2070 correctly refuses. Fixed in
      [lasso-serviceadmin #766](https://github.com/service-lasso/lasso-serviceadmin/pull/766)
      and pinned by [Core #2091](https://github.com/service-lasso/service-lasso/pull/2091)
      (#2090); green on Linux, macOS and Windows.
- [x] #2078: non-confirming v2 `update_check` previews execute without a
      confirmation phrase, bound to plan, service and revision
      ([Core #2088](https://github.com/service-lasso/service-lasso/pull/2088)).
- [x] #2089: ordinary Core archives/npm packages retain current immutable GA
      CLI/TUI publications with a closed stable-ga v4 receipt matching the
      pinned `@cli`/`@tui` providers, verified native/portable versions and real
      consumer behavior ([Core #2093](https://github.com/service-lasso/service-lasso/pull/2093)).
      Historical and protected v3 candidate contracts remain separate.

## Suggested PR order

```text
Core  #2066  docs (this file)                    → develop
Core  #2065  projections 1.1–1.9 + #1974         → develop
Core  #2064  release token threading             → develop   ⎫
Core  #2040  full-suite CI job                   → develop   ⎬ parallel
Core  (new)  v1 lifecycle confirmation           → develop   ⎪
Core  #2038  gate darwin qualification suites    → develop   ⎪
Core  #2039  isolate macOS 503s                  → develop   ⎭
TUI   #183, #184, #186, #187                     → develop   (parallel with Core)
TUI   E2E against filled pages + #185            → develop   (after #2065)
CLI   #93, #92, #94, #95                         → develop   (after #2065)
then  Phase 6 promotions and releases
```

Keep each PR reviewable. Phase 1 may be one PR if it stays focused, or one
PR per projection group (graph+endpoints, variables, health+history,
inbox+queue+audit, meta) if that lands faster.

## Out of scope

Admin template screens (`chats`, `users`, `tasks`, `apps`); a TypeScript/Ink
TUI; direct non-v2 lifecycle as the TUI/CLI source of truth; revealing
secrets; building a darwin native qualification helper; Windows arm64 CLI;
Core process isolation.
