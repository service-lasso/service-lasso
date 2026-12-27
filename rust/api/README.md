# Development gateway and replaceable API

Build the process and API binaries into one target directory. For a disposable
rehearsal, run the following with absolute paths and keep stdin open.

    lasso-gateway WORKSPACE SERVICES CUSTODIAN ENGINE [ENROLLMENT]

Use a fresh owner-only workspace outside the reviewed catalog. CUSTODIAN is
lasso-process-custodian and ENGINE is lasso-api. Provide independent random
ASCII credentials of 32 to 512 bytes through SERVICE_LASSO_API_TOKEN and
LASSO_OBSERVER_TOKEN. LASSO_MCP_READ_TOKEN is optional and must be distinct.
Use synthetic credentials only. The gateway prints the loopback address and
worker PID in its ready event. Closing stdin requests service teardown.

The gateway retains custody and serializes effects. The replaceable policy
worker receives projections over inherited pipes. Generation, request and
revision checks bind responses. Local owner requests can start, stop, restart
or install a catalog service with explicit JSON confirmation. Supply a unique
Idempotency-Key to replay a request after a lost response. The operator read
views and MCP read subset are under development. Unsupported mutations are
denied. No browser access, live handover or default API switch is enabled.

An optional owner-controlled enrollment file identifies an independent private
update root, channel, verification keys and revocations. Enroll a signed
baseline before offering updates. Polling reads local offer.json and policy.json.
Automatic activation requires opt-in. See the updater crate for policy and
tests/update.py for an isolated test authority. There is no production feed
or signing key here. A failed restoration fences requests while service
custody continues. Correct the installation before reopening.

Run tests/gateway.rs with cargo test after building process binaries. Linux
tests/client.mjs uses the unchanged MCP SDK. tests/recovery.py accepts --bin,
--tui and optional --cli paths to installed executables and requires tmux.
These test drivers remain outside the runtime. SPEC-2202 R5 also requires
broader client, workflow, permission and Broker evidence before adoption.

Operator lifecycle accepts admin preview and exact confirmation for start,
stop and restart. Plans expire after two minutes and cannot cross a worker
epoch or state revision. The owner saves an operation before dispatch and
retains a fingerprint for replay. A supervisor crash with unresolved effects
reports unknown_after_crash on reopen. These three synchronous actions cannot
be cancelled once admitted. Their terminal cancel response is too_late.
Other action bindings remain unavailable. The bounded operation ledger
refuses new keys at capacity. No automatic archival is enabled.

Service Admin summary, service list and detail are read-only development
projections. Verify with the catalog-pinned client against real loopback
requests using a synthetic tab credential. Browser login, favorites,
ingress, logs, variables and action controls still
require integration. Native MCP advertises only service list/detail, health
dependency status and configuration drift, with matching resource reads.
Drift reports the original configuration application separately from current
file matches. Only declared configuration files receive opaque IDs. Its runtime status
descriptor requires capabilities that are not all available yet.

An optional LASSO_MCP_LOG_TOKEN enables only service_lasso_logs_summary.
It requires a distinct credential. Current captured lines are redacted before
crossing the worker boundary. Pagination walks backwards with at most 50
entries. Stopped services and evicted windows report source_unavailable.
No path, arbitrary file selector or archive access is granted.

A separate optional LASSO_MCP_AUDIT_TOKEN enables only the MCP audit search
tool. It must be distinct from all other identities. The ordinary MCP reader
cannot list or invoke this tool. The source is the last 128 persisted native
owner lifecycle receipts. Event IDs derive from workspace revisions. Actor,
source and status describe the native effect and its success or rejection,
independent of the enclosing HTTP operation. No idempotency key is sent to
the worker. The receipt store has no Audit hash chain, so the projection
reports unavailable chain verification. Legacy and service-specific Audit
stores and permission-denial history remain outside this projection.

The gateway and policy worker negotiate an 8 MiB JSONL limit on their
inherited pipes. A legacy peer keeps its original 1 MiB ceiling and cannot
receive audit requests. The process custodian limit stays unchanged.
Health requests omit the catalog. Oversized projections return 413 without
restarting the policy worker. The large catalog proof exercises 1,000
services against both the current worker and an original-framing peer.

The operator v2 logs route is owner-only. The custodian records complete
timestamped lines. Only the supervisor reads that window, applies root and
credential redaction and searches the result. A service restart or changed
window invalidates outstanding cursors. Dropped records set the truncation
flag. Missing capture is reported as unavailable. No declared file source,
historical run retrieval or live tail subscription is implied.

Two additional owner-only reads are available. The workflow registry returns
schedule identity, cron, full-definition checksum and step endpoints from
the loaded manifest snapshot. Labels, source paths, parameters and conditions
stay private. This reduced view cannot authorize execution. Manifest changes
require reloading the supervisor.

Local Broker status is disabled by default. Only for isolated development,
provide both LASSO_BROKER_STATUS_TARGET (tcp:PORT, unix:ABSOLUTE_PATH or
pipe:LOCAL_PIPE) and a distinct synthetic LASSO_BROKER_STATUS_TOKEN. The
gateway limits concurrent status reads to four. The status projection omits
key identifiers and all arbitrary payload fields. The selected endpoint
must already be trusted by the supervisor owner. There is no general proxy.

For the installed Linux proof, build the process and API binaries with
`--release --locked --bins` in a shared Cargo target. Run
`python3 rust/api/tests/installed.py /absolute/path/to/target/release`
with pidfd support and access to the public Echo release. The driver copies
only the gateway, API and custodian to a fresh private installation. It
selects disposable loopback ports, verifies cold download and reuse after
reopening, kills only the owned API worker and checks Echo health and
process identity across recovery. Python is the external test controller.

With an installed and stopped service, the owner can use
`POST /api/services/{id}/config` with `{"confirm":true}`. This materializes
declared files without starting the service. The operator v2
`service_configure` preview identifies a single target and the
`materialize_config` effect. Confirmation and replay use the existing
operation ledger. Configuration refuses to overwrite changed declarations.
Review external edits before retrying. Audit search uses action `configure`
and omits file contents. Existing operation readers must understand
`service_configure` before opening a ledger that includes this action.

### Signed channel client continuity (#2290)

The Linux signed trial needs the API examples and binaries, the custody
binaries, and the locked MCP SDK. It runs automatically in the API workflow
and full acceptance controller. The controller provisions its Python signing
library when missing. Run `python3 rust/api/tests/update.py "$CARGO_TARGET_DIR/debug"`
to repeat after building. A second executable compiles the production worker
entry point separately. One SDK client and one browser-session credential
must read the same service at baseline, failed trial rollback, activation,
both recoveries and final rollback. Each stage requires a paired receipt.
This is a local channel rehearsal, without a public signing key, live
catalog promotion or claim about pre-existing deployments.

### Declared lifecycle actions and schedules (#2251)

Opt-in native action runs use the reference POST/GET
`/api/services/{serviceId}/actions/{actionId}/runs` and GET
`/api/services/{serviceId}/actions` collections. POST requires Admin,
`{"confirm":true}` and an Idempotency-Key. Admission returns a durable pending
run; poll the collection for completion. A `mode: "built-in"` leaf declares
`nativeAction: "start"`, `"stop"` or `"restart"` on its own service. Workflow
steps can compose these capabilities. Required service state is enforced before
each effect. Commands, handlers, payload references, arbitrary executable inputs
and unrecognized permission requirements are rejected.

To admit a recurring family, use the same POST with `source: "scheduler"`,
`workflowId: "service.action.schedule"` and the declared `scheduleId`.
`params` must match that enabled schedule's parameters. Supported schedules are
five-field cron with the embedded IANA timezone database; seconds/year fields
and macros remain rejected. Missing timezone means UTC. Declaration policies
are skip-if-running or allow-parallel, and record, retry or disable-schedule.
These bounded native choices are specified in SPEC-2279. Gateway retries require
an explicit retrySafe action and the definite pre-dispatch state refusal; they
never retry authorization, dispatched failure or uncertain effects. There are
three total attempts with at least one minute between attempts. Existing UTC
families preserve their v1 identity, catch-up and ledger bytes on default-policy
replay. New policy-aware families use the v2 reader fence; restoring a v1-only
engine reader requires a consistent pre-admission workspace snapshot, not stripping
policy or rewriting the ledger. Registry discovery does not activate schedules. Retries with
new idempotency keys still identify the same declared family. Cancel its queued
occurrences with confirmed Admin POST `/api/workflows/runs/{runId}/cancel`.
The private ledger is under `.service-lasso/native-state/workflows`, within the
workspace owner's custody. It retains identity, cancellation and uncertain-effect
recovery across gateway restarts. Every dispatch checks the current declaration,
private authenticated owner binding and existing native lifecycle policy.

`node rust/acceptance/scheduled-api.mjs /absolute/path/to/binaries` provisions
isolated generated fixtures and synthetic identities, uses the existing
`state-fixture` binary for private workspace creation on both hosts, runs binaries with an empty
PATH, and emits a JSON result. It observes real UTC recurrence, real service
health/PIDs, policy-worker replacement without service replacement, full gateway
reopen, cancellation, replay, definition revocation and denials. Allow roughly
two minutes. Full gateway shutdown uses the existing service teardown policy;
only policy-worker replacement preserves the live service PID. This focused
native capability proof does not establish arbitrary command or complete
reference action-run response compatibility, Windows acceptance from a Linux run,
live migration, publication or a default runtime switch.

`node rust/acceptance/calendar-api.mjs /absolute/path/to/binaries` exercises
real timezone/list recurrence and lifecycle effects, policy-worker replacement,
reopen, disable/retry behavior, cancellation, declaration revocation and actual
credential rotation with old-family dispatch refusal and new-owner manual effects.
`calendar-legacy.mjs /absolute/baseline/bin /absolute/current/bin` creates a v1
family with the actual #2251 baseline and proves current replay without upgrade.
The baseline gateway is a legacy writer, not a v1-only decoder; separate native
engine tests prove old-reader refusal. Gateway legacy replay CI is Linux-only;
current calendar effects and the engine's version-fence tests run on both hosts.
Controlled-clock DST/overlap/exhaustion tests remain distinct from these real
wall-clock gateway observations. Helper startup/forced-close tests are fixture
custody evidence, not a native crash qualification. Preparation failures report
and retain generated roots; successful controller output follows confirmed
shutdown and removal. These suites do not enable commands, handlers, payload
references, Dagu execution, live adoption or a public qualification claim.

#2383 startup integration accepts optional --noautostart, --port NUMBER and
--port-policy automatic|preferred|fixed after the existing positional paths.
Fixed selection refuses occupied ports; preferred selection uses the existing
unconfigured-range order and retains its bound listener. SIGINT/SIGTERM request
the same owned teardown as stdin EOF. The gateway query dispatcher is unchanged.
Full canonical discovery, reservation-ledger/range integration and launcher
distribution remain staged requirements of SPEC-2383; this hook alone grants no
installed default transition.

### Local MCP standard streams (#2382)

The native gateway also accepts the unchanged MCP stdio SDK when
`SERVICE_LASSO_MCP_STDIO=1`. Provide the usual absolute gateway arguments
and independent HTTP credentials. Set `SERVICE_LASSO_MCP_STDIO_CREDENTIAL`,
`SERVICE_LASSO_MCP_STDIO_ACTOR` and `SERVICE_LASSO_MCP_STDIO_CLIENT_ID`
through a protected process environment. Only protocol frames use stdout.
EOF closes the supervisor. The process capability does not grant HTTP access.

The default scopes are read and log summary. Explicit
`SERVICE_LASSO_MCP_STDIO_SCOPES` must include `service-lasso:read`.
Writes require both `SERVICE_LASSO_MCP_MODE=guarded` and the matching
scope. Disabled transport, unknown modes or scopes and missing identity
are refused before workspace startup. Changing the credential, actor, client
or effective scopes creates a separate operation identity.

Run `node rust/api/tests/stdio.mjs "$CARGO_TARGET_DIR/debug"` after building
the reference and native companions. The SDK driver exercises discovery,
private reads, read-only denial, guarded effects, replay, worker replacement
on Linux, malformed input and EOF. This is a development gateway proof.

For #2544 run `node rust/acceptance/isolation-policy.mjs ABSOLUTE_BIN_DIR`
after building the reference and native fixtures. The dashboard shows declared
policies and degradation. Neither mode enforces resource limits, user changes
or hardening. Requests requiring these protections fail before launch.
