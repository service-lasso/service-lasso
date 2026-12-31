# Unattended migration acceptance

From a clean Linux checkout with Python 3.11+, Node 22/npm, stable Rust and
the Chromium system libraries used in rust-browser.yml, run

    python3 rust/acceptance/run.py > acceptance.json

This provisions locked npm and Cargo dependencies, builds the reference,
creates isolated fixtures and runs the suites sequentially. The browser suite
downloads its own browser. The signed trial uses Python cryptography or
installs it in a temporary venv if missing. Use --prepared to reuse installed
npm dependencies. No running service, existing workspace, external identity
provider or operator credential is an input. Diagnostics go to stderr. Never
point a proof at a live installation.

The default exits nonzero if any suite fails, a required journey is absent,
or reference descriptors extend beyond the native proof. The JSON distinguishes
the selected scope's result from full qualification. Each new parity suite
under this directory receives the absolute binary directory and must assert
its issue's behavioral contract and exit nonzero on missing evidence.

| Suite | Required behavior |
| --- | --- |
| browser, workflow-scheduling, migration | #2245–2247 login and revocation, controlled time and restart, legacy readback and rollback refusal |
| http.mjs | #2248 compare actual dispatch, aliases, auth profiles, reconnects and errors |
| mcp.mjs | #2249 all guarded and read-only tools, resources and templates |
| resume.mjs | #2274 Linux log cursor recovery, disconnects, logout and run replacement |
| operations.mjs | #2250 durable audit, archive, cancellation and restart |
| scheduled-api.mjs | #2251 supervised runs, scheduling and recovery |
| calendar-api.mjs | #2279 real declared IANA/calendar effects, policy/reopen/denial proof; controlled-clock DST stays in the native engine tests |
| calendar-legacy.mjs | Actual #2251 baseline writes a v1 UTC family, current gateway replays its identity without upgrade (Linux CI) |
| calendar-fixture-custody | Shared-helper startup/forced-close faults, bounded event observer and generated preparation retention; not native crash qualification |
| providers.mjs | #2252 service declarations and Broker interoperability |
| clients.mjs | #2253 installation, updates and client matrix |

## Focused proof

Use --scope contracts on Linux for native checks, inventory, descriptor
equality, unchanged MCP SDK and Broker. Use --scope native on Linux or Windows
for locked builds and a fresh five-file bundle. The controller checks both
successful operation and a deliberate failure after service start, including
exit status and workspace removal. It records the SHA-256 of every binary.
Neither focused scope can qualify migration.

The bundle runs offline without Python, Node, Cargo, user data or network
access beyond loopback. Copy the acceptance executable from debug/examples
and lasso-gateway, lasso-api, lasso-process-custodian and lasso-process-fixture
from debug into one trusted directory. Run from that directory with
`./acceptance .` (Windows `.\acceptance.exe .`). The second argument
`--inject-failure` deliberately exits 1. The gateway gets an empty PATH.
Only a generated host-local workspace is used. The runner suppresses response
bodies in failures, reports the failed stage and retains the private workspace
if shutdown cannot be confirmed.

## Maintaining coverage

inventory.cjs scans TypeScript API literals, selected server, proxy and MCP
dispatch conditions, delegated handlers and embedding exports. It compares
guarded capability discovery against the declared union, hashes descriptors
and records resource and template identifiers. Dispatch decisions include
denials and repeated conditions. They cannot be counted as unique endpoints
or proof of client behavior. Review changes in reference.json after running
`node rust/acceptance/inventory.cjs --record` on a freshly built reference.
Update the executable checks and matching coverage in run.py together.
The runner currently exercises five tools, three resources and three
templates. The remaining entries are listed in outsideNativeProof.

### Operation evidence (#2380)

Run `node rust/acceptance/operations.mjs "$CARGO_TARGET_DIR/debug"` after building
the process and API binaries and examples. The controller requires four named
Rust tests, SDK redaction, and four SDK observations covering owner loss,
check and download cancellation, and install replay. A filtered test run with
zero matches fails. The shorter `--audit-only` run leaves cancellation open
and cannot qualify the operations suite.

### Linux catalog and unchanged operators (#2253)

After the native build, run
`node rust/acceptance/clients.mjs "$PWD/rust/api/target/debug" --linux-operators`.
Requires Linux with tmux and public catalog network access. CI provisions
tmux. The controller installs pinned CLI and TUI releases in a new private
cache, checks offline reuse and hashes, and selects the Rust companion from
the verified TUI archive. It uses six unchanged CLI commands, observes a
real TUI refresh across worker loss with the same process and service, and
runs cold/warm Echo installation and recovery. No account, prepared operator,
API token or pre-existing service is required. Full Linux mode also holds one
catalog TUI pane across a signed trial refusal, activation, two recoveries and
rollback, with six fresh service observations and CLI reads alongside API and
MCP checks. The trial uses disposable signing keys; the catalog CLI may still
be Go. Full mode remains red until Admin, embedding, upgrade and supported-host
coverage (#2289, #2290) pass independently.
The contracts and full scopes use measured SDK receipts from mcp.mjs.
Each receipt separates successful calls, resources, templates and denials.
Only completed writes count. The runner reports missing names in
outsideNativeProof. The native-only scope cannot establish SDK parity,
so it conservatively lists the entire SDK inventory as unverified.
The bundle independently checks eleven reader tools, audit search, seven
resources and seven templates. The SDK also verifies separate logs,
configuration and lifecycle identities and terminal operation inspection.
The catalog fixture exercises an existing verified cache entry. It does
not qualify a cold download, a release channel or a production workspace.

For #2304, full mode stages and installs an ordinary tarball under an
empty private consumer. The test checks the catalog-only package gates,
compiles native and legacy TypeScript calls against installed declarations,
then reruns the six-export proof using package resolution in that consumer.
It requires the same host binaries as the workspace test. No registry write
or published release is involved.
The contracts scope exercises authenticated GET /api/dependencies and
GET /api/dependencies/{id}/dependents against real reference and native
listeners. Compare complete response bodies, including shortest paths
through a diamond and missing-target semantics. Native selectors are
decoded once and validated with the catalog identifier rules. A reverse
lookup exceeding 4,096 cumulative ancestor entries returns HTTP 413.
This covers explicit manifest dependencies. Provider resolution, health
diagnostics and full support bundles have independent proof obligations.

### Full suite receipts (#2324)

The final HTTP, operation, schedule, provider and client checks verify the
driver's JSON independently of its exit code. Each driver emits one JSON
object on stdout. Send diagnostics to stderr. The controller rejects malformed
or duplicate keys, an unexpected suite name, incomplete required cases, focused
runs, unsupported work, and HTTP comparisons tied to another reference digest.
It reports safe counts and the exit code, including when the child exits
unsuccessfully. It omits raw case labels, identities, locations and artifacts.
A green focused driver alone cannot qualify a full migration.

## HTTP baseline (#2263; parent #2248)

`node rust/acceptance/http.mjs ABSOLUTE_BIN_DIR --focused` compares actual
reference and native dashboard listeners using generated service definitions.
Build the reference first with `npm ci && npm run build`. Query strings and
percent-encoded service IDs must preserve the selected service. The receipt
also reports native auth/origin/role and malformed-input denials, and verifies
natural shutdown before cleanup. Neither listener starts fixture services.
The reference's implicit local-root behavior is not claimed as native auth
parity; native authentication checks are separately labeled.

Without `--focused` the same command exits nonzero while its explicit
`outsideNativeProof` list is nonempty, even when every focused assertion passes.
Configuration, updates, diagnostics, ingress and streaming/reconnect remain
parent #2248 obligations. Descriptor hashing records inventory provenance;
it does not constitute behavioral coverage.

### Isolated viewer ingress

The Linux contracts scope runs ingress.mjs using an ephemeral Ed25519 issuer,
the reference request policy and three real native gateway launches. It needs
no account, external provider or credential. The gateway only opts in when
both LASSO_VIEWER_INGRESS_PUBLIC_KEY (32 bytes as lowercase hex) and
LASSO_VIEWER_INGRESS_WORKSPACE are configured by its launcher. That launcher
must bind the issuer and workspace to this owner. The ready event then carries
a fresh viewerChallenge. The profile is limited to GET /api/services. It
cannot log in, issue sessions, use MCP or request effects. The authority signs
the exact UTF-8 newline-separated fields in ingress.mjs without a final newline.
Requests expire within 30 seconds and consume one nonce each. Only 4096 live
nonces can be held, and a backward clock blocks admission until it catches up.
The private issuer never runs inside the native server. This development
profile does not establish compatibility with an unsigned proxy, production
issuer deployment, other roles or administrative operations.

### Explicit Linux embedding profile (#2289)

The contracts and full scopes automatically run all six JS exports using
the built Rust binaries. To repeat after the build, run
`node rust/acceptance/embedded.mjs "$PWD/rust/api/target/debug"`.
Only the embedding client and test controller require Node. Native starts
take canonical absolute servicesRoot and private workspaceRoot directories,
plus native with a trusted bin directory and distinct fresh 32-byte admin
and observer credentials encoded as lowercase hex. Never populate those
options from HTTP inputs or service manifests. The native handle exposes
url, port, ownerPid and stop. The native app wraps that handle as apiServer.
Other launch options fail before startup. Ordinary package calls are unchanged.
This does not establish Node Server compatibility, cross-host qualification
or the separately packaged Admin browser journey.

### Production-format receipts (#2328)

The full controller validates both the supported and independent refusal trials
against the current host and the five executable hashes. A zero process status
with outstanding automation still fails qualification. The summary reports
counts only and tracks live handover and release separately. Run
`python3 -B rust/acceptance/test_migration_evidence.py` for the negative cases.

### Selected action and setup ownership (#2413)

On Linux, build the API examples, gateway, state and process fixtures and the
pinned Rust TUI `contract_probe`. Set `SELECTED_PROBE` and
`SELECTED_PROBE_SHA256` to the absolute probe path and its SHA-256, then run
`action-forms.mjs`, `selected-actions.mjs`, and
`selected-setup-interruption.mjs`, and `selected-setup-fault.mjs` with the binary directory. The first compares
unchanged reference DTOs; the others exercise authenticated HTTP, actual
command and setup effects, revocation, replay and supervised owner loss. The
controlled fault proof retains its private fixture and marker after uncertain custody. The
proofs use generated private catalogs and do not qualify an installed package.

The Linux-only #2723 diagnostic is separate from the unchanged direct
`queue-reviews.mjs` trial. Build `queue_phase_overlay.py` from a clean committed
revision, passing that revision, a private Cargo target directory, and the
SHA-256 pins of `queue_phase_hook.rs` and the overlay recipe. Run
`queue-phase-reviews.mjs` with the normal binary directory, generated gateway,
revision, generated gateway SHA-256, and normal gateway SHA-256. The generated
gateway is a test fixture only. Both gateway trees are held by separate isolated
subreapers, and their executable images are pinned in sealed memory.
`node --test rust/acceptance/queue-phase-subreaper.test.mjs` exercises private
channel refusals; neither this fixture nor its settled control proves recovery
from an in-flight journal interruption.
