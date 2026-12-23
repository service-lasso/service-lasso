# Native scheduled action proof · #2251

SPEC-2202 R5.2251 defines this focused capability. The independent reviewer and
PR record bind results to the exact candidate; this document defines the proof
and retains the failed observation that drove the custody-path correction.

Run from a clean checkout with one absolute Cargo target directory:

```
cargo build --locked --manifest-path rust/state/Cargo.toml --bins
cargo build --locked --manifest-path rust/process/Cargo.toml --bins
cargo build --locked --manifest-path rust/api/Cargo.toml --bins --examples
node rust/acceptance/scheduled-api.mjs /absolute/target/debug
```

The black-box controller creates private disposable workspace, catalog,
credentials and loopback port. Runtime binaries receive an empty PATH. It
asserts actual fixture health and PID, persisted run/occurrence identity, next
real UTC minute effects, two confirmed workflow task outcomes, cancellation
across reopen, changed current-definition denial, authorization/confirmation
and unsupported-capability denials, redacted HTTP projections and private
ledger contents. It terminates only its owned policy child to verify API-worker
replacement preserves the live service PID; full gateway reopen separately
verifies durable identity with the existing service teardown policy. Exit must
be zero and JSON `ok` true; assertions or failed teardown exit nonzero. A failed
unconfirmed shutdown retains fixture data for the owning worker to inspect.

Linux local execution verified all nine reported scenario groups. Local API
formatting, Clippy with warnings denied and the complete API Rust test suite
also passed. Linux and Windows `Native API compatibility` CI runs execute the
same black-box proof; their exact-candidate results belong to the PR. A Linux
run never substitutes for Windows acceptance.

The first local implementation used a sibling `.service-lasso/native-workflows`
directory. The protected configure/reopen test failed with `legacy state requires
migration`, and the initial black-box gateway reopen exited 1. Moving the ledger
under the existing allowed `.service-lasso/native-state/workflows` fixed the
regression; the core workspace admission guard remains unchanged. Both affected
proofs were rerun successfully. Failed fixture directories remain worker-owned
until verified process teardown and cleanup; they are never runtime inputs.

Limits: native built-in start/stop/restart and unconditional workflows only.
No command/handler interpreter, arbitrary payload references, Dagu execution,
unknown permission requirements, general cron/timezones, automatic discovered
schedule adoption, synchronous reference run result parity, live migration,
release qualification or default switch is claimed. Broader parity remains
tracked by parent #2202 and #2207.

The first hosted Windows proof failed during initial startup after all native Rust
tests passed. Its Node-created directory did not establish Windows owner-only
ACLs; mode bits only suffice on Unix. The controller now uses the existing native
`state-fixture ROOT create` exclusive private-workspace primitive on both hosts.
The workspace ownership gate remains unchanged. Startup/shutdown diagnostics now
report only bounded known error classes and never raw stderr or synthetic secrets.
Hosted rerun binds this correction to its exact candidate.
