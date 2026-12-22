# Disposable native supervisor experiment

SPEC-2185 R3 / Core #2188. This opt-in standalone crate is not built, installed or
started by Core and never opens a workspace. The recovery path uses serde JSON
and getrandom for private credentials. Run the original fixture experiment:

```sh
cargo test --locked --manifest-path rust/supervisor/Cargo.toml -- --nocapture
cargo run --locked --manifest-path rust/supervisor/Cargo.toml -- experiment
```

The original `experiment` supervisor creates only fixed engine and service modes
of its own executable. The separate `recover` path is described below.
It owns actual `Child` handles and private stdin/stdout pipes. The worker owns an
OS-assigned numeric loopback listener. Independent probes read its process-lifetime
identity without the engine. The engine cannot launch processes or access a
workspace. Generation-tagged `PING` and `STOP` instructions travel over its owned
pipe; the supervisor rejects stale generations before forwarding or acting.
Replacement revokes the previous generation before stopping it. A dead or failed
replacement leaves no active engine; the caller can retry or shut down. This original fixture API is
an in-memory single-coordinator experiment, not a persistent lease or an upgrade
protocol. It does not claim protection against malicious code under the same OS
identity.

`shutdown` revokes authority, attempts both engine and worker cleanup, closes
control pipes, waits briefly for EOF exit, then kills only retained owned handles
and observes exit under a deadline. Drop uses the same path. Worker EOF also
provides a parent-lifetime fail-safe; fixtures create no grandchildren. No PID
lookup or arbitrary adoption is used. Unexpected EOF is tested directly, not
represented as machine-reboot or supervisor hard-kill qualification.

The native integration proof runs twenty alternating planned/crash replacements
with continuous independent listener probes; asserts stable identity and PID,
new-generation operation, stale `STOP` refusal, full shutdown, listener rebinding,
and an independently owned unrelated fixture remaining responsive. Failure cases
cover service and replacement readiness timeouts (return only after owned exit),
recovery after failed replacement, caller drop and control EOF. Socket reads, readiness and replies have deadlines. OS termination failure
is returned by explicit shutdown; Drop is best effort and cannot report errors.

Host evidence is separate: local Linux execution is recorded in the issue/PR;
`rust-supervisor-pilot.yml` runs the same locked tests and demo on native Linux
and Windows. macOS remains unqualified. These tests do not prove descendant-tree
control, persistent leases, PID-reuse resistance, port reservation transfer,
service policy, production authentication, rollback, supervisor replacement,
reboot recovery, 100-cycle qualification or a 72-hour soak. Those remain later
migration work under #2185. API outage and reconnect time are not measured here.

The library accepts the experiment executable path for test wiring; callers must
supply the built executable, not a user-controlled command. No product entry point
uses this API. The control protocol and public Rust API are experiment-local.

## Real supervised recovery (SPEC-2194 R2 / #2196)

This additional opt-in command accepts only an explicitly selected trusted local
engine and disposable snapshot. It does not use Core's normal startup:

```sh
LASSO_PROTOTYPE_TOKEN=synthetic-client-token cargo run --locked \
  --manifest-path rust/supervisor/Cargo.toml -- recover ENGINE SNAPSHOT
```

The continuously owned numeric IPv4 loopback API accepts authenticated HTTP/1.1
GET only. Use `x-service-lasso-admin-token`. Requests have 16 KiB headers and a
300 ms read deadline; forwarded responses have a 1 MiB limit and a 300 ms total
read deadline. Slow/abandoned clients have bounded impact on this serial pilot
proxy. Bodies, transfer encoding, absolute URLs and scheme-relative URLs are
rejected. Only the path is forwarded, using a separate OS-entropy per-launch
credential. Client credentials are never forwarded; the worker receives neither
prototype nor ordinary API token. There is no HTTP control surface.

The private stdin control protocol is one JSON object per line (16 KiB maximum,
unknown fields denied). Its authority is possession of the parent pipe, not the
client API credential. Commands are:

```json
{"action":"crash","generation":1}
{"action":"activate","generation":2,"engine":"/trusted/engine","snapshot":"/disposable/beta.json"}
{"action":"shutdown","generation":5}
```

`activate` may omit engine or snapshot to retain that part of the last healthy
selection. `crash` and `shutdown` accept no selection fields. Every command must
carry the current generation. A stale, malformed or unknown command emits
`rejected` without effects; malformed oversized/incomplete input closes the
control session and tears down owned children. EOF is also full teardown.

Stdout emits JSON lines with event, api (stable origin), generation, enginePid
(nullable), workerPid, workerAddress (raw host:port) and workerIdentity. Events:
`ready`, `recovering`, `recovered`, `retrying`, `activating`, `activated`,
`rollback`, `rolled_back`, `rejected`, `exhausted`, `shutdown`. The worker remains
independently responsive with its original identity and listener across engine
transitions. Ready means the claimed IPv4 origin, actual owned PID and fresh
generation passed two authenticated health probes separated by 100 ms and an
owned-child liveness check. These are bounded observations, not a permanent
health promise. Each launch/revocation gets a fresh generation; delayed old
responses cannot be returned after revocation. Authenticated requests during
transitions/exhaustion receive HTTP 503 with `{"error":"engine unavailable"}`.

Unplanned actual child death is detected without a restart instruction, on the
20 ms event loop. Automatic recovery uses 100/200/300 ms backoff, no more than
three starts per ten seconds, and independently no more than three consecutive
failed starts even with slow launches. Readiness waits are two seconds. Once
exhausted, automatic starts and activation stop; explicit shutdown/EOF remain.
The stable API listener and worker persist until teardown. No process-name scan
or arbitrary PID adoption occurs. Owned handles remain termination authority.

An activation first revokes routing, then starts the candidate. The healthy
binary/snapshot **path pair** is a separate selection and is changed only after
candidate health succeeds. Failed candidates are stopped and the immediately
prior healthy pair is launched with a new generation and revalidated; failed
restoration enters exhausted state. Paths are trusted local test inputs, not
immutable package copies: changing/deleting the prior files can make restoration
fail. No installation, download, binary verification, persistent journal or
production update authority is implied.

For a visible same-client outage proof only, `LASSO_RECOVERY_DELAY_MS` adds a
bounded 0–8000 ms wait before recovery/activation/restoration. It defaults to
zero; 6500 ms lets the existing TUI's five-second poll observe unavailability.
The stable API and independent worker remain responsive during the wait.

Native proof with both actual binaries built:

```sh
python3 rust/supervisor/tests/real_recovery.py SUPERVISOR ENGINE
```

Linux proves external kill through a pidfd after validating the actual engine
executable and supervisor parent. Windows drives the supervisor crash command,
which terminates its retained owned child handle; it is separately labeled as
controlled crash evidence. Both hosts prove stable authenticated API, continuous
worker observations, distinct nonempty inventories, successful activation,
malformed-snapshot and incompatible-binary rollback to the immediately prior
selection, failed automatic-start exhaustion, failed fallback, stale mutation
denial, partial-client bound, EOF/full teardown and unrelated-process safety.
The native Windows/Linux workflow runs it with the real engine compiled from
the same checkout. It supplements the original fixture tests without changing
their acceptance obligations. Same-TUI proof is separately owned by #2197.
