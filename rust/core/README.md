# Native lifecycle development path

Use an isolated private workspace and a separately reviewed services directory.
The supervisor owns its lease, processes and output. The local pipe is privileged.
Never attach it to a socket or forward raw logs to remote clients. This path
does not claim a live TypeScript workspace or take ownership from stored PIDs.

Build the process binaries and this crate into the same CARGO_TARGET_DIR.
Run the following from the repository root with absolute path arguments.

    cargo build --locked --manifest-path rust/process/Cargo.toml --bins
    cargo test --locked --manifest-path rust/core/Cargo.toml -- --include-ignored
    lasso-native plan SERVICES
    lasso-native lock SERVICES
    lasso-native supervise WORKSPACE SERVICES CUSTODIAN

The ignored Echo test downloads the catalog release. Plan and lock print JSON
without acquiring artifacts. Supervise emits a generation and accepts one JSON
request per line on inherited stdin. Use list, status, logs or health to inspect
state. Supply serviceId and the latest generation for start, stop, restart,
install, configure or update. Closing the input requests teardown. An interrupted start
is reconciled under the next lease. Uncertain custody blocks further mutations.

Install is explicit. Configure materializes declarations for an installed, stopped
service without fetching or spawning. Repeat configuration verifies existing
files and preserves data; it never repairs external changes. Status reports
configured only when bounded declared files and native directories verify,
without exposing their contents. Start reuses this same materialization path
and revalidates cached artifacts offline. To update,
stop the service, change only its version or same-repository artifact selection,
refresh any supplied lock and request update. A failed acquisition preserves
the prior selection. Restore the original manifest and lock before starting it.
Generated files must still match expected bytes. Reconcile external edits
explicitly. User data stays in the original per-service working directory.

The runtime supports direct trusted executables, catalog commands, bounded
file materialization and loopback TCP and HTTP health checks. It does not
provide arbitrary setup scripts or proxy ingress. The API owner can reserve
operation keys before effects. The 128-entry receipt ledger refuses new keys
at capacity until archival is implemented. The separate recent audit view is
bounded. This remains an opt-in development path under SPEC-2202.

Launch preflight rejects unsupported policy declarations across the plan,
including Broker materialization, required isolation protections,
setup, hooks, interactive input and legacy health checks. Such services can
still be inventoried. Direct execution requires an explicitly supported
manifest. Explicit @node/@python/@java execservice consumers require a configured
provider; use its verified executable with consumer arguments and declared provider
environment below consumer overrides. Provider status is readiness without a daemon.
Global exports and the other remaining provider declaration groups stay separately
tracked under #2252. Run `node rust/acceptance/providers.mjs ABSOLUTE_BIN_DIR --focused`
for real Node/Python/Java consumers and inventory drift checking; this controller
requires those interpreters plus javac and the state-fixture binary to create an
owned private workspace on both operating systems. Without --focused the command fails closed
and reports the remaining aggregate requirements. HTTP readiness uses one deadline across connect, write and all
partial reads. A service cannot extend its budget by trickling status bytes.

The native run directory supplies SERVICE_ROOT and SERVICE_PATH. Its data
and .state directories supply SERVICE_DATA_PATH and SERVICE_STATE_ROOT.
These variables are reserved and available during manifest expansion. The
supervisor checks both directories for redirects before launch and keeps
the original run directory across inventory changes. This contract isolates
native writes from the source catalog. Legacy service data still needs a
verified migration before any production handover.
