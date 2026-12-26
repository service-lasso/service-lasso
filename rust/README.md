# Rust Core pilot

[Milestone #2185](https://github.com/service-lasso/service-lasso/issues/2185)
tests three parts of a potential native Core. TypeScript still owns every
live workspace. Nothing in this directory is a production daemon, an installer
or an updater. The native programs run without Node. The comparison harness
uses Node to call the production TypeScript implementation.

## What compatibility means here

| Area | Evidence required | Outside this pilot |
| --- | --- | --- |
| [Snapshot planner](engine/) | Same service IDs, ordered edges, startup and shutdown, provider choices, endpoint impact, platform selections and errors as the [reference](compat/reference.mjs) on the tested inputs | Full manifest parsing, every locale, downloads and execution |
| [Operator API](engine/) | Existing Rust TUI shows the snapshot on Stack, Dashboard and Graph, including empty input. Protected reads require a token. Writes fail. | Live status, event continuity, lifecycle actions, full SDK compatibility |
| [Supervisor](supervisor/) | A disposable service keeps its process identity and listener during fixture engine replacement and crash. Stale commands fail. Full shutdown releases the listener. | Real service adoption, descendants, supervisor restart, signed update activation or rollback |

The planner and supervisor run independently. The supervisor test replaces
a fixture engine. It does not swap the API server or prove that an attached
client reconnects. Compare service identities and edges against the selected
input, since the catalog changes over time.

## Reproduce from the repository root

Use Node 22, npm and a Rust toolchain supporting edition 2024. The commands
below use a POSIX shell. Run them in an isolated development checkout.

```sh
npm ci
npm run build
node --test rust/compat/compat.test.mjs
export CARGO_TARGET_DIR="$PWD/rust/engine/target"
cargo test --locked --manifest-path rust/engine/Cargo.toml
cargo build --locked --release --manifest-path rust/engine/Cargo.toml
engine="$CARGO_TARGET_DIR/release/lasso-engine-prototype"
node rust/compat/runner.mjs -- "$engine" plan
node rust/compat/benchmark.mjs
node rust/compat/benchmark.mjs -- "$engine" plan
unset CARGO_TARGET_DIR
cargo test --locked --manifest-path rust/supervisor/Cargo.toml -- --nocapture
cargo run --locked --manifest-path rust/supervisor/Cargo.toml -- experiment
```

The comparison workflow runs the frozen fixtures first and then regenerates
the catalog fixture inside its disposable checkout. Regeneration overwrites
the fixture. Review its allowlisted fields before retaining any new snapshot.
Use only synthetic endpoint references and no workspace credentials. Run
only trusted candidates. Checking final fixture contents cannot detect all
transient writes or actions outside the temporary directory.

Report compiler, host, input size and build profile alongside timings.
Compare fresh processes on the same host. The harness also executes the
reference in-process for correctness, which has different startup costs.
Neither measurement predicts live API latency or upgrade downtime.

See [SPEC-2185](../.governance/specs/SPEC-2185-rust-core-pilot.md) for the
acceptance criteria. Keep operator artifacts in their existing catalog
sources. No binary from these experiments belongs in the npm package.
