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
