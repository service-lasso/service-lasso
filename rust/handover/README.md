# Linux lifecycle lock rehearsal

SPEC-2202 R7, issue #2218. This proof always creates a new private directory
under /tmp. It has no interface for existing workspace paths, process adoption
or service execution. It uses the reference Linux process fingerprint and
exclusive lock filename. Rust refuses every existing lock. Recovery of an
abandoned lock is exercised by the reference owner.

Run the following from a built checkout with Node 22 and Linux procfs.

    export CARGO_TARGET_DIR="$PWD/rust/handover/target"
    cargo test --locked --manifest-path rust/handover/Cargo.toml
    cargo build --locked --manifest-path rust/handover/Cargo.toml --example owner
    node rust/handover/tests/reference.mjs "$CARGO_TARGET_DIR/debug/examples/owner"

The test controller uses the actual reference inspector, ages the native
lock beyond the stale interval and waits through a complete acquisition
timeout. It then checks release, reacquisition and recovery after killing
only its child. The peer runs with an empty search path. No credentials are
used. A failed rehearsal retains its directory for inspection.

The reference and native owners must see the same Linux PID namespace,
clock and executable paths. The fixture assumes a trusted local account.
Release compares directory and file identity and exact contents before
unlink. The legacy protocol has no atomic compare-and-unlink primitive, so
it cannot exclude a malicious same-account replacement between these steps.
This rehearsal does not authorize automatic production transfer, prove
Windows ownership, or convert service state.
