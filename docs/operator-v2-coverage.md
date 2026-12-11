# Operator v2 coverage matrix

Scope: current `develop` operator/v2 contract. This is not native, ROOT, or GA
qualification evidence.

Implementation plan for filling the remaining advertised projections and the
GA follow-up work: [`development/operator-v2-parity-plan.md`](development/operator-v2-parity-plan.md) (issue #2066).

## Contract operations

| Operation | Core test | CLI test | TUI test | Cross-client |
| --- | --- | --- | --- | --- |
| discovery | `tests/operator-v2-contract.test.js`; `tests/operator-v2-routes.test.js` | `tests/core-client.test.js` | `internal/api/operator_*_test.go` | `verify-v2-clients.mjs` |
| services | `tests/operator-v2-routes.test.js` | `tests/core-client.test.js`; `real-core-read-acceptance.test.js` | `internal/api/operator_*_test.go` | `verify-v2-clients.mjs`; mutable harness |
| detail | `tests/operator-v2-contract.test.js` | `tests/core-client.test.js` | `internal/api/operator_*_test.go` | mutable harness |
| graph | `tests/operator-v2-routes.test.js` | `tests/core-client.test.js` | `internal/api/operator_graph_test.go` | TUI terminal E2E |
| reconciliation context | `tests/durable-reconciliation-context-http.test.js` | `tests/core-client.test.js` | `internal/api/operator_context_http_test.go` | `verify-v2-clients.mjs`; mutable harness |
| lifecycle availability | `tests/operator-v2-contract.test.js`; `tests/operator-v2-routes.test.js` | `tests/real-core-durable-acceptance.test.js` | `internal/api/operator_*_test.go` | mutable harness |
| preview | `tests/operator-v2-contract.test.js`; `tests/operator-v2-routes.test.js` | `tests/real-core-durable-acceptance.test.js` | `internal/api/operator_mutations` tests | mutable harness |
| execute | `tests/operator-v2-contract.test.js`; `tests/operator-v2-routes.test.js`; `tests/operator-v2-non-confirming-execute.test.js` (#2078) | `tests/real-core-durable-acceptance.test.js` | `internal/api/operator_mutations` tests | mutable harness |
| operation readback | `tests/operator-v2-contract.test.js`; `tests/operator-v2-routes.test.js` | `tests/real-core-durable-acceptance.test.js` | `internal/api/operator_*_test.go` | mutable harness |
| cancel | `tests/operator-v2-contract.test.js`; `tests/operator-v2-routes.test.js` | `tests/real-core-durable-acceptance.test.js` | `internal/api/operator_*_test.go` | mutable harness |
| v2 error envelope | `tests/operator-v2-contract.test.js`; `tests/operator-v2-routes.test.js` | `tests/core-client.test.js` | `internal/api/operator_*_test.go` | negative cases |
| stale revision 409 | route tests | `real-core-durable-acceptance.test.js` | client tests | mutable harness |

## Advertised journeys

Discovery advertises `overview`, `detail`, `lifecycle`, `graph`, `variables`, `endpoints`,
`health_history`, `inbox`, `queue`, `audit`, `logs`, `config`, `setup`,
`declared_actions` and `updates`. Form routes expose supported input and truthful
availability; advertisement does not grant every mutation. Metadata reads and
`service_meta_patch` use the existing preference store with a separate CAS
revision. The additive patch capability is advertised only on explicit
`GET /api/operator/v2/discovery?metadata=cas`; the default response preserves the
released TUI read-capability decoder. Opted-in clients validate the scoped
`metadata_revision` binding, operator profile and config-write scope. PATCH
continues to check actual permissions and expected metadata revision. `mutationSemantics: unavailable` continues to describe the absence of
system-wide all-writer atomic definition edits; metadata CAS does not claim that
stronger guarantee. History is consumed under the closed `detail`/`lifecycle` journeys; metadata is discovered by its existing capabilities. There are no `history`, `meta` or `removal` identifiers in the current TUI journey enum, so those are not invented here.

Core #2065 / AC-P2065-1..4 provides actual projections, exercised over a real
Core HTTP server by `tests/operator-v2-projections.test.js` in `npm run test:v2`:

- Graph: dependency→dependent edges, provider kinds and positively referenced
  missing nodes; groups contain at most 16 edges and pages at most 10 groups.
  Source: [dependency graph](reference/dependency-graph-api.md).
- Variables: manifest/global/runtime/derived names and `set`/`unset`/`masked`
  resolution, with no values. Broker and sensitive variables are masked.
- Endpoints: [existing endpoint sources](reference/endpoints-contract.md), with
  protocol and nullable allocated port. Availability requires a running lifecycle
  and a current runtime allocation; it is not independent socket ownership proof.
- Health history: newest-first [durable transitions](reference/service-health-history.md),
  status filter and health-only summaries, with no original check details.
- History: actor-visible durable operations, setup outcomes, action runs, update
  checks, start traces and recovery restart records, merged newest-first.
  Both `kind=` (current TUI) and `filter=` (plan) select lifecycle/setup/action/update.
  A selected kind reads only its own sources. Unknown-after-crash lifecycle/update
  operations retain that status. Setup/action history has no corresponding closed
  outcome enum, so selecting such an outcome fails with typed source_unavailable;
  it cannot blank unrelated lifecycle history or invent a terminal outcome.
- Inbox: [existing store](reference/operator-inbox.md), visible-only default,
  filter/service selection, metadata without details or action payloads.
- Queue: [existing store](reference/operator-action-queue.md), open-only default,
  status/service selection, no evidence or execution payloads.
- Audit: [runtime and service audit](reference/audit.md), general-read AND audit
  permission, action/status/service filters and integrity metadata. Guarded action
  target IDs supply per-service association; request bodies are never copied.
- Meta: own source revision, partial favorite/position PATCH, stale 409, explicit
  null layout reset, legacy-writer serialization and restart persistence. Corrupt
  metadata fails closed. Legacy fractional/out-of-range coordinates remain valid
  for v1; v2 refuses them with a typed source error. New v2 coordinates are
  integers within ±100000. Every changed write gets a fresh revision nonce, and
  GET/CAS/readback share the legacy writer lock.

Inbox unread and queue pending counts on the service list derive from these
stores; an unavailable optional store produces a null count while service
browsing remains available. Explicit feed reads still fail closed. Global records with no service association use reserved `@runtime`.
Projection pages carry workspace/runtime-instance/actor/filter-bound opaque cursors and retain a bounded
60-second snapshot for append-stable continuation. Expired/evicted snapshots
require a refresh. Audit reads currently bound acquisition to 500 source events.

The confirmed lifecycle proof starts a real fixture child through v2 preview /
execute / durable readback, verifies its history/audit association and current
endpoint allocation, then stops it. These are source integration proofs, not
published-package or native qualification. The existing forms and logs suites
remain separate compatibility proofs.

Client synchronization is tracked by #2066 Phase 4: the current TUI variable
validator accepts configured/resolved/unresolved/unavailable, while the approved
plan and Core use set/unset/masked. The Phase 4 real-Core matrix must verify the
updated client. No client compatibility PASS is inferred from Core route tests.

## Admin read projections (#2066 / TUI #190)

Authenticated `GET /api/operator/v2/security`, `/mcp`, `/network`, `/installed`
and `/routes` return real source-backed pages with strict `limit`/`cursor`
queries, at most 25 rows and the existing 60-second bound snapshot. The default
discovery contract stays compatible with published clients. New clients read the
additive route and handle its typed availability result.

| Route | Source and projected metadata |
| --- | --- |
| `security` | Runtime auth policy booleans, effective known permissions, built-in group/permission catalogue and configured identity-provider kinds. |
| `mcp` | Effective disabled/read-only/guarded transport mode and the existing public advertised tool/resource inventory. Enabled inventory requires actual MCP read scope, workspace read, Host/Origin and rate-limit admission. |
| `network` | Existing service network metadata, finite protocol/exposure/source, nullable port and actual running allocation availability. Other valid URL schemes and unnegotiated port zero have nullable metadata. |
| `installed` | Discovered service/provider declaration, declared version, actual installed/configured/running state and separately recorded installed GitHub release tag. |
| `routes` | Existing effective route metadata, provider, configuration source, state, protocol/port, running state and explicitly marked generated Traefik intent. |

Endpoint display uses the existing route metadata privacy predicate. Hidden or
oversize names have a `~<ordinal>` placeholder scoped by the explicit service ID.
Snapshot row IDs use source ordinals within the 128-byte ID limit. Generated
proxy names use bounded display metadata and preserve hidden source identities.
Rows omit resolved URL locations, commands, actor claims and credential values.

MCP inventory describes public advertised support. Per-actor mutation authority
comes from guarded availability and confirmed execution. Its private snapshot
binding includes effective mode and authenticated actor/client/profile/canonical
scope set. A changed mode, identity or scope set requires fresh pagination.

`tests/operator-v2-admin-projections.test.js` covers the closed source shapes and
privacy/legacy boundaries. `tests/operator-v2-admin-routes.test.js` exercises all
five populated HTTP reads, real OAuth/refusals, canonical cursor binding, mode
transition, actual rate-limit backoff, strict queries and confirmed installation
readback. Both run under `npm run test:v2` and `v2-product-e2e.yml`.

### Runtime telemetry (#1973)

`GET /api/operator/v2/telemetry` returns a read-only, `Cache-Control: no-store`
admin projection backed by the current runtime telemetry producer. It accepts
the same `limit` (1–25, default 25) and opaque `cursor` as the other admin read
projections. Cursors bind to the runtime instance and the authenticated actor,
client, permission profile and effective scope set. The default discovery
roster stays compatible with published clients.

The route requires authenticated `workspace:read` and `service:diagnose` access
and applies Host and Origin admission. OAuth callers need both
`service-lasso:read` and `service-lasso:logs:read`.

All rows carry `rowId`, `scope: "runtime"` and a common UTC `observedAt`.

| Row kind | Projected metadata |
| --- | --- |
| `exporter` | Exporter and continuous-export status, export mode, endpoint/header configured flags, interval, in-flight flag, last attempt/result and bounded HTTP status. |
| `api_summary` | Request buffer capacity, retained, dropped, total observed and retained mutating request counts, plus producer service and signal counts. |
| `api_status` | Counts for observed HTTP status classes `1xx` through `5xx` and `unknown`. |
| `api_latency` | Counts for observed latency buckets `lt_50ms`, `50_249ms`, `250_999ms` and `1s_plus`. |

An observed empty buffer returns zero counts and no bucket rows. An unavailable
or invalid source returns HTTP 503 `source_unavailable`. The response omits
collector locations, header values, payloads, request and trace identifiers,
route strings, attributes, paths and raw errors. A read never starts an
exporter or sends telemetry to a collector, including in dry-run mode.

Stack uptime, restart counts, health transitions and check latency samples
remain available through their existing service projections.
`tests/operator-v2-telemetry.test.js` and
`tests/operator-v2-telemetry-routes.test.js` run in `npm run test:v2` and the
Core lane of the product E2E wrapper. TUI #190 tracks client adoption of all six
admin read projections.

## Broker, catalog, and local instances (TUI #192)

These routes use the same v2 envelope and authenticated workspace-read boundary
as the other Service Admin projections. The three collection GETs accept
`limit` and `cursor` and return `{rows, snapshotId, sourceRevision, nextCursor,
expiresAt, truncated}`.

| GET route under `/api/operator/v2` | Row fields and source |
| --- | --- |
| `/secrets-broker` | `rowId`, `provider`, `namespace`, `ref`, `status`, and `serviceIds`. Group the managed inventory rows by provider source ID and namespace to build the tree. Service IDs come from matching workspace Broker references. The projection uses the Broker management inventory and excludes secret values, hashes, and prefixes. |
| `/catalog` | `rowId`, `packageId`, `displayName`, `category`, `approved`, `installed`, `serviceId`, and `installedVersion`. The installed flag describes catalog registration and the version comes from the currently discovered service declaration. |
| `/instances` | `id`, `name`, `baseUrl`, `status`, and `lastSeen` from the host registry. Local operators receive one row per stable workspace ID. Names use the registry ID because the registry stores no display name. An ambiguous active generation or an endpoint without a matching loopback origin yields a null `baseUrl`. |

Catalog install proceeds under `/api/operator/v2/catalog/:packageId/install`.

1. `GET /availability` returns the currently selected default release,
   target service, archive checksum, `expectedRevision`, and availability.
2. `POST /preview` takes `{expectedRevision}`. The response includes that
   selection, a `planId`, expiry, and the required confirmation ID and phrase.
3. `POST /execute` takes `{planId, expectedRevision, idempotencyKey,
   confirmationId, confirmationResponse}`. Core checks the `service:install`
   entitlement and validates the exact preview through the sensitive install
   gate. The installer verifies the archive bytes before publishing and
   refuses an occupied destination. An exact idempotent retry returns the same
   durable operation.
4. `GET /api/operator/v2/operations/:operationId` returns `{operation}`,
   including status, phase, outcome, and target service ID. On success the
   service declaration appears in `/installed`. That projection independently
   reports the service lifecycle's installed, configured, and running flags.

The `operator-v2-secrets-broker`, `operator-v2-catalog`, and
`operator-v2-instances` unit and HTTP route tests run under `npm run test:v2`.
The route fixtures exercise Broker paging and privacy, local registry selection,
and catalog confirmation through durable installation and readback.

## Fleet and recovery

Core #2066 and TUI #191 add a runtime scope with its own revision and ordered
preview targets. `GET /api/operator/v2/runtime/availability` reports actual
start-all and stop-all preflights. POST `runtime/preview` accepts the action and
its expected runtime revision. POST `runtime/execute` requires the exact public
preview, confirmation and idempotency fields. New accepted fleet operations
retain dependency order and return `scope: runtime` with no service ID.
Existing MCP records keep their prior target ordering. Each accepted retry reads
its original durable claim before requesting a new mutation. A changed request
under the same key conflicts. Operations remain readable after Core restarts.
New execution still requires the current definitions, executables, graph,
allocation, runtime generation, trusted actor and explicit approval.

Core #2120 adds two guarded runtime actions without changing the released
default discovery shape. `GET /api/operator/v2/runtime/availability` continues
to return exactly the start-all and stop-all capabilities that released TUI
clients strictly decode. The same route accepts `?actions=extended` to add
`runtime_reload` and `runtime_set_autostart` plus `startup: { autostart }`.
Both actions use the same server-issued preview, exact phrase, idempotency and
durable operation path as the other fleet actions.

`runtime_reload` has the v1 reload effect: it stops the currently running
services in shutdown order and starts them again in dependency order through the
existing orchestration executor. It uses the v1 `service:reload` permission,
operator `service-lasso:lifecycle:write` guarded authority and required
confirmation; preview effects are `[reload_runtime]`.

`runtime_set_autostart` persists the same startup settings as
`PUT /api/runtime/settings/startup` through the shared writer. Availability is
available when the actor holds the v1 `service:configure` permission; it does not
use `no_mutation_required` because the target value is chosen at preview. The
preview body is `{actionId, expectedRevision, autostart}` and effects are
`[enable_autostart]` or `[disable_autostart]`. The execute body never accepts
`autostart`; the bound preview value is read from the guarded confirmation plan,
so an execute attempt that adds or changes `autostart` is rejected with
`invalid_request`. Extra fields, missing or wrong-typed values return 400, stale
revisions return 409, and mismatched confirmation phrases return 409.

`GET /api/operator/v2/services/:id/recovery` returns actual bounded recovery
history and doctor availability. Diagnostic observers can read it in read-only
mode. The confirmed `service_recovery_doctor` action uses the existing service
preview and execute routes, diagnostic permission, operator lifecycle-write
scope and exact declared executable bindings. Raw commands, output, credentials
and paths are omitted. Unreadable or malformed history returns a source error.
Doctor and fleet operations disclose cancellation as unsupported.

| Contract | Core proof | Client integration |
| --- | --- | --- |
| Fleet availability, preview, execute | `tests/operator-v2-fleet.test.js` real dependent daemons and reverse shutdown | TUI #191 |
| Exact durable retry and reconnect | `tests/operator-v2-fleet.test.js` persisted operation IDs and ordered targets | TUI #191 |
| Runtime reload and autostart (#2120) | `tests/operator-v2-fleet-runtime-actions.test.js` extended opt-in, reload, bound autostart, permission and audit | Extended TUI follow-up |
| Transport and actor boundaries | `tests/operator-v2-fleet.test.js` OAuth roles, Host/Origin, expiry and private session | TUI #191 |
| Recovery history and doctor | `tests/operator-v2-fleet.test.js` real success/failure, redaction and restart readback | TUI #191 |

Fleet restart requires two separately previewed and confirmed stop/start
operations. The second uses a fresh live preview. The Core contract is specified
in `.governance/specs/SPEC-2066-v2-fleet-recovery.md`.

## Service reload (#2100)

`service_reload` is a supported per-service v2 capability. Availability is true
only when the service declares `actions.reload` and its lifecycle is currently
running; otherwise it reports `supported: true`, `available: false` with the
closed `dependency_blocked` reason (not declared or not running). It uses the
same preview/execute plan, definition/allocation/generation revision binding,
operator `service-lasso:lifecycle:write` scope, confirmation phrase and
idempotency/durable-operation path as `service_restart`; the guarded
confirmation policy remains required. Execution invokes the manifest-declared
reload action through the existing `runServiceAction` path, records the durable
operation outcome and updates lifecycle `lastAction`/`actionHistory` like v1.
Unit action/availability mapping is covered by
`tests/operator-v2-contract.test.js`; real HTTP availability, confirmed success
and declared-action failure are covered by `tests/operator-v2-fleet.test.js`.
Both run under `npm run test:v2`.

Durable operation cancellation is acknowledged while a guarded execute is in
flight. Cancel is exempt from the workspace-wide runtime mutation gate so it can
reach the operation store, where its own cross-process lock and atomic write
serialize it against the executing operation; the execute then observes the
durable cancellation request and settles as `cancelled`. Conflict-free
interleaving of an in-flight execute and `cancel` is covered by
`tests/operator-v2-fleet.test.js`.

## Executable gates

Core:

```sh
npm run build
npm run test:v2
npm run test:v2:coverage
GO=/path/to/go node scripts/verify-v2-clients.mjs
GO=/path/to/go node scripts/verify-v2-mutable-clients.mjs
```

`test:v2` and `test:v2:coverage` create owned per-run workspace and registry
state and print the retained state directory as a TAP comment. Explicit
`SERVICE_LASSO_WORKSPACE_ROOT`, `SERVICE_LASSO_INSTANCE_REGISTRY_PATH` and
`SERVICE_LASSO_HOST_PORT_REGISTRY_PATH` overrides travel together as three
absolute, distinct paths. They require fresh registry leaves and an absent or
empty workspace. The wrapper validates canonical paths against normal runtime
defaults and preserves preexisting workspace/registry data by refusing it.
Each invocation keeps the complete eleven-file v2 roster and concurrency one.
Node TAP, coverage output and actual close exit/signal pass through.

CLI:

```sh
npm run build
node --test tests/core-client.test.js tests/real-core-acceptance.test.js tests/real-core-durable-acceptance.test.js
node --experimental-test-coverage --test tests/core-client.test.js
```

TUI:

```sh
go test ./...
go test -coverprofile=/tmp/tui.cover ./...
node scripts/run-local-e2e.mjs --suite v2 --core-dir <clean-core> \
  --expected-core-revision <40-char-sha> --output-dir /tmp/tui-e2e \
  --npm-cli <npm-cli.js> --python <python>
```

## Measured coverage (24 November 2026)

- Core `operator-v2.js`: 99.68% lines, 75.00% branches, 100.00% functions.
- Core `src/server/index.ts`: 15.54% lines with the v2-only suite; it contains all
  non-v2 runtime routes, so this is not a v2 contract percentage.
- TUI `internal/api`: 55.3% statements; `internal/app`: 56.9%; `internal/coreentry`:
  75.8%.
- CLI targeted v2 tests pass; line coverage is not yet enforced.

The actual gate is the operation matrix above. Whole-repository line coverage is
not 100% and is not claimed.

## Durable service removal (#1543)

The following routes use the standard v2 envelope. Fields below are under
`data` for successful responses.

| Route | Request | Response |
| --- | --- | --- |
| `GET /api/operator/v2/services/:id/removal-form` | No query or body | `serviceId`, `definitionRevision`, `generation`, `categories`, `availability`, and the removal-only `expectedRevision` |
| `POST /api/operator/v2/services/:id/preview` | `actionId: "service_remove_retain_data"`, `definitionRevision`, `expectedRevision`, and `input: { retainData: true }` | Standard service preview with `planId`, revisions, generation, target, finite `effects`, and expiring `confirmation` |
| `POST /api/operator/v2/services/:id/execute` | Same `actionId`, `planId`, `expectedRevision`, `confirmationId`, `confirmationResponse`, `idempotencyKey`, and `confirm: true` | HTTP 200 with `{ kind: "accepted", operation }` |
| `GET /api/operator/v2/operations/:operationId` | Existing actor-owned operation lookup | `{ operation }` with service ID, status, phase, outcome, correlation ID, timestamps and `cancellationSupported: false` |

The form requires authenticated workspace read access. Availability gives
`service_running`, `service_protected`, `service_has_dependents`,
`permission_denied`, `platform_unsupported` or `source_unavailable` with a null revision when Core
cannot grant removal. Stop the service explicitly before previewing. The
reserved `@` namespace, Core baseline services, providers, and services with
any registered dependent are ineligible. Windows returns
`platform_unsupported` for otherwise eligible services because moving the
directory can preserve ACLs that would expose retained data.

Preview and execute require the administrator profile, guarded
`service-lasso:config:write` scope and Core `service:configure` permission
alongside workspace read access. Execute echoes `confirmation.id` and
`confirmation.phraseKey` as `confirmationId` and `confirmationResponse`.
The caller sets `confirm: true` after explicit operator consent, using the
same sensitive permission gate as #2070. Changed custody or revisions require
a fresh preview. An exact authenticated replay returns the same stored
operation within the durable operation retention window, even after removal.
Changing the request under the same idempotency key returns a conflict.

Preview reports `detach_registration`, `remove_eligible_artifact`,
`retain_data` and `retain_recovery`. Those effects apply to the categories
and removal revision returned by the form. On success Core atomically detaches
the service directory from active
discovery. Its registration and all in-tree installed runtime artifacts
disappear together from the active location, and the service disappears from
fresh `services` and `installed` projections. Core preserves the complete
original tree at a private, same-filesystem custody location. That includes
manifest/config, user data, backups, logs, private recovery and original
artifact bytes. Data outside the service tree and generation-wide reservations
stay in place. There is no data purge or restore option in this API. Preview
and audit omit host paths and retained contents.

Read the operation outcome before reporting success. A crash with no persisted
authoritative result can leave the operation `unknown_after_crash`. Core
preserves custody and leaves the operation available for reconciliation
without dispatching removal again. Removal tests run in the Core lane of
`e2e:v2`, including real managed start/stop, confirmation, retention,
projection disappearance and operation replay.

## Released service registration

Additive operator/v2 routes wrap the existing v1 released-service registration
(`POST /api/runtime/actions/importService`). They are not advertised in the
default discovery response, so released clients keep the byte-compatible
contract.

- `GET /api/operator/v2/register/availability` returns the registration
  availability, the policy `expectedRevision`, and the public allowlist as
  `[{repo}]`. Repository names only; no tokens, credentials or paths. An actor
  without the v1 `service:configure` permission gets
  `reasonCode: permission_denied` rather than a mutation attempt.
- `POST /api/operator/v2/register/preview` accepts exactly
  `{expectedRevision, repo, tag, expectedCommit, expectedManifestSha256}`. It
  applies the same `owner/repo`, tag, 40-hex commit, 64-hex digest and
  publisher-allowlist validation as v1, resolves the release provenance and
  manifest without mutating the services directory, and returns a `planId`,
  the selected release identity with `targetServiceId`, and a server-issued
  confirmation id/phrase. The selection is stored server-side and bound to the
  guarded plan; execute cannot supply a new selection.
- `POST /api/operator/v2/register/execute` accepts exactly
  `{planId, expectedRevision, idempotencyKey, confirmationId,
  confirmationResponse}`. The confirmation is validated and consumed through
  the same guarded confirmation machinery used by catalog install, with the
  existing sensitive `service:configure` policy. Execute then runs the same
  durable registration transaction as v1 (allowlist, release provenance,
  manifest digest, checksum bindings and direct-child import) and returns
  `{kind: "accepted", operation}`.

Registration operations keep their v1 `sro_<32hex>` identity and durable store.
`GET /api/operator/v2/operations/:operationId` projects them from that store,
actor-scoped like `GET /api/operator/operations/:id`, into the v2 operation
shape with `status`, `phase`, `outcome` and `serviceId`. Completed maps to
`succeeded`, conflict to `failed`, and an unresolved interrupted outcome to
`unknown_after_crash`. Exact idempotent retries return the same operation id.
Missing or extra fields are `invalid_request` 400, a stale revision is
`revision_conflict` 409, and a wrong or reused confirmation phrase is refused
like catalog execute.

Tests: `tests/operator-v2-register.test.js` and
`tests/operator-v2-register-routes.test.js`, both part of `npm run test:v2`.

## Config history and restore (#2123)

These routes use the standard v2 envelope. They never return backup file
content. Fields below are under `data` for successful responses.

| Route | Request | Response |
| --- | --- | --- |
| `GET /api/operator/v2/services/:serviceId/config/backups?limit=&cursor=` | Authenticated workspace read | `serviceId`, `currentHash`, paged `revisions` with `revisionId`, `createdAt`, `actor`, `reason`, `previousHash`, `currentHash`, `validationStatus`, and `page.nextCursor` |
| `GET /api/operator/v2/services/:serviceId/config/backups/:revisionId/diff` | Authenticated workspace read | `serviceId`, `revisionId`, `backupHash`, `currentHash`, `lines` (`context`, `added`, `removed`), `truncated` |
| `GET /api/operator/v2/services/:serviceId/config/drift` | Authenticated workspace read | Closed `serviceId`, `checkedAt`, `configured`, `summary` and `files` projection without absolute host paths |
| `POST /api/operator/v2/services/:serviceId/config/backups/:revisionId/restore/preview` | `{ expectedRevision }` | `planId`, `expectedRevision`, `revisionId`, `backupHash`, `currentHash`, `diffSummary`, and expiring `confirmation` |
| `POST /api/operator/v2/services/:serviceId/config/backups/:revisionId/restore/execute` | `{ planId, expectedRevision, idempotencyKey, confirmationId, confirmationResponse }` | HTTP 200 with `{ kind: "accepted", operation }` |

The list and diff routes are bounded: each revision text is at most 400 output
lines and 4096 characters per line, and values for sensitive keys use the
existing v2 redaction rules, showing the key with `[redacted]`. Revision IDs
must be one of the service's actual backup IDs; unknown, malformed and traversal
IDs return `404 not_found`. The drift projection reuses
`buildServiceConfigDriftReport`, omits absolute paths and never resolves secret
values.

Preview and execute use the same guarded confirmation machinery as other v2
executes and the v1 config-save sensitive policy: Core `service:configure`
permission with a maintainer profile and `service-lasso:config:write` scope.
Preview binds the service, revision ID, backup hash and current file hash into
the plan. Execute re-reads the current file and backup; a changed current hash
or backup hash returns `409 revision_conflict`. Restore writes the backup
content through `saveServiceConfigDocument`, so the current file is itself
backed up before replacement, and records the same style of config-save audit
event. The durable operation is readable at
`/api/operator/v2/operations/:operationId`; an exact authenticated retry returns
the same operation. Tests cover list paging and non-disclosure, diff redaction
and truncation, drift shape, restore success and new backup creation, wrong
confirmation, stale hash, idempotent replay, closed request grammar and
permission denial in `tests/operator-v2-config-history.test.js`.

## Remaining non-v2 gaps

- macOS privileged native helper/ConPTY lanes.
- Authentic native originals, independent ROOT admission, qualification, GA.
- Follow-on TUI #190 screen adoption, Core #1973 telemetry and CLI/TUI
  adoption of Core #1543 remain tracked in the operator parity plan.
- Follow-on TUI #190 screen adoption and Core #1543 safe removal remain tracked
  in the operator parity plan.

## Passive HTTP check samples (#1973 graph slice)

Selected contract: `.governance/specs/operator-v2-selected/HEALTH-CHECK-SAMPLES-AMENDMENT.md`
AC-HCS-1..6. GET `/api/operator/v2/health-check-samples?serviceId=...` accepts
1..25 distinct known IDs with authenticated runtime identity and workspace:read.
It returns the first effective configured HTTP check's real monitor observations,
up to 60 chronological samples in 900 seconds per service. No new probe schedule
is introduced: launch the normal CLI with `SERVICE_LASSO_MONITOR=1` to opt into
the existing monitor (default off; explicit `monitor:false` overrides it). The
product wrapper forwards `monitor` and `monitorIntervalMs`. Existing monitor
requires enabled monitoring, enabled restart
policy, and installed/configured/running lifecycle. Disabled restarts can retain
`onCrash:false,onUnhealthy:false`. A configured check with no observations is
configured with an empty sample list. The existing monitor boot snapshot remains
unchanged; changing the current check yields an empty projection until a matching
source runs (normally after restarting the runtime). Reads never probe or mutate
the recorder. Buffer state disappears with its runtime generation.

Direct real HTTP/timer proof and denied/invalid/isolation/configuration/window
proof: `npm run build && node --test tests/health-check-samples.test.js`. Existing
`tests/recovery-monitor.test.js`, v2 contract/routes, health-state and health-timeout
suites guard compatibility. This slice does not complete uptime/restart/incident
work in #1973 and is not native/release qualification.

All v1 service lifecycle POSTs (install, config, start, stop, restart and
reload) require explicit `confirm: true`, including loopback callers. Omitted
or false confirmation returns HTTP 409 `confirmation_required`. The pinned
Service Admin follows Core confirmation projections; durable client mutations
continue to use the existing operator/v2 preview and execute contract.

### Non-confirming execute (#2078)

A preview whose guarded policy needs no confirmation (`update_check`) reports
`confirmation.required: false`. Execute it with `planId`, `idempotencyKey` and
`expectedRevision`, and omit or null `confirmationId` and `confirmationResponse`.
Core binds the request by recomputing the deterministic plan identifier for that
service and revision. A plan for an action that requires confirmation never
matches this path and is refused with `confirmation_required`.


## Service terminal contract (#1869)

`/api/operator/v2/services/:id/terminal` exposes actual managed-session metadata,
read-only viewer attachment, cursor output and detach. Input is a separate,
short-lived exclusive grant obtained only by exact preview and confirmation.
There is no durable terminal controller or reusable legacy grant. The viewer is
bound to the authenticated actor/client, service, native session and runtime
provenance. Final retained output remains readable for its unchanged closed
session; output pages report continuation, latest sequence and retained gaps.

`tests/operator-v2-terminal.test.js` covers ownership, expiry, confirmation,
canonical source admission/replacement and bounded frames. Actual HTTP tests in
`tests/operator-v2-terminal-routes.test.js` cover closed JSON/query grammar,
OAuth scopes/profiles, Host/Origin, read-only mode, backoff and the acknowledged
Linux OS-private session without admin-token transfer. Both are included in
`npm run test:v2` and the native platform workflow.

`scripts/verify-operator-v2-terminal.mjs` runs checksum-verified published Echo
and the pinned PTY helper on Linux, macOS and Windows. It preserves direct owner
and legacy proofs while exercising actual v2 HTTP e input, one-use confirmation,
source-loss revocation, immediate disable/detach, native child-observed 80×24 and
120×32 geometry, clean exit, final frames and retained-output gaps. These Core
proofs do not claim TUI client adoption or interactive TUI coverage; #189 owns
that separate delivery.

## Config apply, declared-action run and inbox/queue review (#2128)

These three operator mutations were served only on Admin/v1. They are now on
operator/v2 so the TUI can drive them.

### Config apply (`config_patch`)

| Route | Body | Response |
| --- | --- | --- |
| `GET /api/operator/v2/services/:serviceId/config-form` | — | Scalar fields. `readonly: false` only when the caller holds guarded `config_patch` authorization (maintainer profile, `service-lasso:config:write`) and `service:configure`. |
| `POST /api/operator/v2/services/:serviceId/config-preview` | `{ expectedRevision, operations: [{ op: "set", selector, value } \| { op: "unset", selector }] }` | Standard v2 preview with `actionId: "config_patch"`, `effects: ["materialize_config"]` and a typed confirmation phrase `confirm config-patch <nonce>`. |
| `POST /api/operator/v2/services/:serviceId/execute` | `{ planId, expectedRevision, idempotencyKey, confirmationId, confirmationResponse }` | `{ kind: "accepted", operation }` with `operation.actionId: "config_patch"`. |

- **Selectors.** Only the published scalar selectors are accepted: enabled, autostart, serviceorder, monitoring.*, restartPolicy.*, updates.* and files.enabled.
- **Values.** Each value is checked against its declared type and constraints.
- **Refused input.** Environment, commands, paths and secrets are not selectable. Unknown selectors return `unsupported_selector`, duplicate selectors return `invalid_request`, and a no-op edit returns `validation_failed`.
- **Preview writes nothing.** Core stores only the operation list and hashes of the current and draft content. The draft itself is never stored or returned.
- **Execute re-checks before writing.** It derives the draft again from the current bytes. It refuses with `revision_conflict` if the file, the draft or the definition revision changed since the preview.
- **Saving and audit.** The save goes through the same backup-first editor as the v1 PUT, so a restorable backup is created. The audit event is `service.config.save`.
- **Replay.** An exact replay returns the original operation. A consumed confirmation cannot apply twice.

### Declared action run (`declared_action_run`)

- `action-form` marks each declared action `available` with `expectedRevision` when all of these hold:
  - The caller holds guarded `declared_action_run` authorization (operator profile, `service-lasso:lifecycle:write`).
  - The caller has the `service.action.run` permission.
  - The action's `requiredState` is satisfied.
- If `requiredState` is not met, the action shows `dependency_blocked`.
- Actions that require a payload show `unsupported_capability`. operator/v2 does not serve inline or referenced payloads yet.
- **Preview:** `POST /services/:serviceId/preview` with `{ actionId: "declared_action_run", definitionRevision, expectedRevision, input: { declaredActionId } }`. The input schema is closed.
- **Execute:** the generic execute route, with the phrase `confirm declared-action-run <nonce>`.
- **Binding:** the plan is bound to the exact action definition and definition revision. Any change before execute returns `guarded_plan_changed`.
- **Run and audit:** execution runs the action as a confirmed manual run and audits `service.action.run`.

### Inbox and queue review

| Route | Body | Response |
| --- | --- | --- |
| `PATCH /api/operator/v2/inbox/:rowId` | `{ expectedRevision, op: "mark_read" }` or `{ expectedRevision, op: "set_visibility", visibility: "visible" \| "hidden" }` | `{ rowId, sourceRevision, status, visibility }` |
| `POST /api/operator/v2/queue/:rowId/acknowledge` | `{ expectedRevision }` | `{ rowId, sourceRevision, status }` |
| `POST /api/operator/v2/queue/:rowId/defer` | `{ expectedRevision, deferredUntil }` | `{ rowId, sourceRevision, status }` |

These writes are reversible preferences, so they follow the `service_meta_patch` contract rather than the guarded-plan contract. They carry no typed confirmation.

- **Permission.** The caller needs `workspace:read` and `service:configure`.
- **Revision binding.** `expectedRevision` is the `sourceRevision` of the projection page the client read. Core recomputes that exact page (same route, query and actor binding) from current state. If anything changed since the read, it returns `revision_conflict`.
- **No double apply.** A repeated request after success is refused, not applied twice.
- **Deferral limits.** `deferredUntil` must be a future UTC time within one year.
- **Audit.** Each write records `operator.inbox.mark_read`, `operator.inbox.set_visibility`, `operator.action.acknowledge` or `operator.action.defer`.
- **Capabilities.** Inbox rows list `inbox_mark_read` and `inbox_set_visibility` in `capabilityIds` for permitted callers.
- **Discovery.** Discovery advertises `inbox_mark_read`, `inbox_set_visibility`, `queue_acknowledge` and `queue_defer` with binding `projection_revision` only when the client sends `mutations=cas`. Older clients reject any available non-read capability while `mutationSemantics` is `unavailable`.

Coverage: `tests/operator-v2-mutations.test.js` (in `npm run test:v2`) and the updated `tests/operator-v2-forms.test.js`.

### Queue plan execution (#2133)

Open, service-scoped queue rows whose source kind has a remediation publish a deterministic `planId` (`queue-plan-<remediation>-<hash>`). Every other row keeps `planId: null`.

| Source kind | Remediation | Preview effects |
| --- | --- | --- |
| `update` | `update_check` | `check_update`, `acknowledge_queue` |
| `config_drift` | `service_configure` | `materialize_config`, `acknowledge_queue` |
| `blocked_start` | `service_start` | `start_runtime`, `acknowledge_queue` |
| `failed_check`, `recovery` | `service_restart` | `restart_runtime`, `acknowledge_queue` |
| `diagnostic`, `manual`, or a row with no service / `@runtime` | none (`planId: null`) | |

- **Preview:** `POST /api/operator/v2/queue/:rowId/preview` with `{ expectedRevision }`, where `expectedRevision` is the `sourceRevision` of the queue page the client read. It is CAS-bound exactly like acknowledge and defer. It returns an operator/v2 preview with `actionId: "queue_plan_execute"`, the row's `serviceId`, the service's definition revision, generation and model epoch, and `expectedRevision` equal to the page revision.
- **Refusals:** a row with no plan returns `unsupported_capability`. A remediation that cannot run in the current service state returns `dependency_blocked`. A stale page returns `revision_conflict`.
- **Typed confirmation:** the remediation starts, restarts, configures or checks a service, so the plan always needs `confirm queue-plan-execute <nonce>`.
- **Permission:** the caller needs `workspace:read`, `service:configure` and `service:start`. The guarded policy for `queue_plan_execute` (operator, `service-lasso:lifecycle:write`) and the remediation action's own guarded policy are both asserted, so a plan never grants more than the remediation itself allows.
- **Execute:** the generic `POST /services/:serviceId/execute`, with the closed body `{ planId, idempotencyKey, expectedRevision, confirmationId, confirmationResponse }`. Core recomputes the bound queue page from current state, re-preflights the remediation and refuses any drift. It then runs the remediation through the runtime facade as a durable operation. On success it acknowledges the row. An exact replay returns the original operation.
- **Audit:** `operator.action.plan_execute`, with the remediation, its status and whether the row was acknowledged.
- **Discovery:** only when the client sends `mutations=cas&plans=queue`, discovery advertises `queue_plan_execute` with `confirmationPolicy: "required"` and binding `projection_revision`. Clients that send only `mutations=cas` (TUI 2026.12.11 and earlier) reject unknown available capabilities, so they never see it. `plans` without `mutations=cas`, or any value other than `queue`, returns `invalid_request`.

Coverage: `tests/operator-v2-queue-plan.test.js` (in `npm run test:v2`).
