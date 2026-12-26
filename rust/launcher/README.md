# Native operator entrypoint

This development binary implements explicit operator launch for #2405. The
ordinary installed entrypoint stays unchanged until #2383 and #2384 qualify it.

Build with `cargo build --locked --manifest-path rust/launcher/Cargo.toml`.
Run the resulting service-lasso binary in a trusted checkout with
`cli --core-url http://127.0.0.1:17883 instance status` or `tui --connect`.
The selected checkout catalog is executable authority. The launcher reads
services/@cli or services/@tui under SERVICE_LASSO_SERVICES_ROOT (default
./services). The private cache lives under SERVICE_LASSO_WORKSPACE_ROOT
(default ./workspace). No client is fetched during startup, help or version.
A client must have been prepared before its informational commands work.
The current transitional TUI companion has no version mode, so that exact
release reports the verified catalog version. The existing public CLI is
still a legacy build. Only separately identified Rust candidates can supply
Rust-only acceptance evidence.

On Linux x64, run `python3 rust/launcher/tests/clients.py ABSOLUTE_BINARY`
for the generated offline fixture, add `--published` for a real network trial,
or use `--cli ABSOLUTE_RUST_CLI --tui ABSOLUTE_RUST_TUI` to exercise actual
candidate commands in a generated offline cache. The test controller builds
the fixtures. Each child runs with an empty PATH. A failed test retains the
printed private directory. No installed user workspace is inspected.

## Staged canonical runtime (#2383)

Global help/version require no catalog or workspace. Runtime serve requires a
closed component manifest digest embedded at build time; ordinary unqualified
builds refuse it. The approved packaging path builds gateway, policy worker and
custodian first and binds their exact fixed-name bytes, source, version and host.
A fresh private workspace provides the staging directory security boundary.
The launcher re-hashes copied bytes and checks held/named file and directory
identities before and after launch, retaining files until owned child exit.
These checks detect observed drift under the trusted same-UID filesystem model;
they do not claim resistance to hostile concurrent same-UID writes or renames.
No runtime digest, component path or authority override exists.

The existing gateway still owns API, MCP, updates, service custody and shutdown.
Canonical instance/start/stop/restart use authenticated current-workspace binding,
existing role credentials and the same verified socket. The gateway retains the
legacy-visible command lock for its lifetime. Restart validates flags, environment
and component identity before stopping, then waits for confirmed owner cleanup.
A lost wrapper never authorizes foreign-state retirement. Native start preserves
the durable autostart policy; explicit baseline bootstrap parity is tracked by
#2454. Configured reservation-ledger/range and remaining legacy command parity are
still unqualified. The installed default and production catalog remain unchanged.

Product source archives are built with rust/launcher/packaging/build.py using an
explicit matching host, exact clean source revision and candidate version. The
qualify.py reader checks the exact archive digest and closed USTAR payload, then
launches the actual gateway and custodian with an empty PATH, exercises a real
service and verifies EOF/signal/confirmed-stop teardown, candidate API versions
and tampered-component refusal. The separate archive-bound lifecycle controller
exercises start/restart, preserved-owner preflight refusal, occupied destination
readiness failure, role refusal and one-document output. Linux worker recovery
uses retained pidfd identity; that specific check is separately classified on
other hosts. The shared
Native Core launcher distribution workflow invokes this same product path on
Linux/Windows; generated results do not replace #2384 published qualification.
