# Linux and Windows lifecycle lock rehearsal

SPEC-2202 R7, issues #2218 and #2233. This proof always creates a new private
directory under /tmp on Linux or the current user temporary directory on Windows. It has no interface for existing workspace paths, process adoption
or service execution. It uses the reference host process fingerprint and
exclusive lock filename. Rust refuses every existing lock. Recovery of an
abandoned lock is exercised by the reference owner.

Run the following from a built checkout with Node 22 and Linux procfs. On
Windows use the equivalent commands in Bash, with `owner.exe` as the example
filename. The dedicated workflow runs both platforms.

    export CARGO_TARGET_DIR="$PWD/rust/handover/target"
    cargo test --locked --manifest-path rust/handover/Cargo.toml
    cargo build --locked --manifest-path rust/handover/Cargo.toml --example owner
    node rust/handover/tests/reference.mjs "$CARGO_TARGET_DIR/debug/examples/owner"

The test controller uses the actual reference inspector, ages the native
lock beyond the stale interval and waits through a complete acquisition
timeout. It then checks release, reacquisition and recovery after killing
only its child. The peer runs with an empty search path. Windows retains only its temporary
directory and SystemRoot environment values. No credentials are
used. A failed rehearsal retains its directory for inspection.

The reference and native owners must see the same Linux PID namespace,
clock and executable paths. The fixture assumes a trusted local account.
Release compares directory and file identity and exact contents before
unlink. The legacy protocol has no atomic compare-and-unlink primitive, so
it cannot exclude a malicious same-account replacement between these steps.
This rehearsal does not authorize automatic production transfer or convert
service state.

Windows creates root and state directories atomically with an explicit protected
DACL for the current account, relative to held parent handles. It pins those
directories against rename/delete, rejects reparse points, verifies owner/DACL,
and compares volume/file identity and bytes before release. Release marks the
held lock object for deletion rather than deleting by a subsequently replaced
pathname. The native fingerprint comes from the current process handle, image
path and original UTF-16 command line; incomplete or invalid identity fails
before lock publication. No native API inspects or adopts a caller-supplied PID.
The unit cases preserve replaced, changed, hardlinked and existing records and
reject unavailable identity. Reference recovery, including its legacy stale
record semantics, remains in the existing TypeScript owner.

The cross-owner controller exercises both directions of exclusion, verifies
the real reference inspector recognizes the native identity, ages that record
beyond the stale interval, preserves a changed record on failed native release,
then proves release/reacquisition and reference recovery after terminating only
its native child. Static cross compilation is a portability check; only hosted
Windows execution is Windows behavior evidence. The legacy protocol still
assumes a trusted local account, and this fixture does not claim defense against
a malicious same-account writer racing a contents check or the reference
protocol’s pathname deletion. macOS is outside this rehearsal.
