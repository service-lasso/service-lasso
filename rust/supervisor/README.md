# Disposable native supervisor experiment

SPEC-2185 R3 / Core #2188. This opt-in standalone crate is not built, installed or
started by Core. It has no dependencies and never opens a workspace. Run:

```sh
cargo test --locked --manifest-path rust/supervisor/Cargo.toml -- --nocapture
cargo run --locked --manifest-path rust/supervisor/Cargo.toml -- experiment
```

The supervisor creates only fixed engine and service modes of its own executable.
It owns actual `Child` handles and private stdin/stdout pipes. The worker owns an
OS-assigned numeric loopback listener. Independent probes read its process-lifetime
identity without the engine. The engine cannot launch processes or access a
workspace. Generation-tagged `PING` and `STOP` instructions travel over its owned
pipe; the supervisor rejects stale generations before forwarding or acting.
Replacement revokes the previous generation before stopping it. A dead or failed
replacement leaves no active engine; the caller can retry or shut down. This is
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
