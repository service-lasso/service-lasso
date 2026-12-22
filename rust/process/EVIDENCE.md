# SPEC-2202 R3 evidence

Development #2205; source reference develop d4d02cef. All executions use explicit
owned fixture binaries and temporary ports/lease files. No live workspace state.

Local Linux 7.0.0-48-generic, rustc 1.99.0 (b940084d7 2026-09-28), cargo 1.99.0.
CARGO_TARGET_DIR=/tmp/sl2205 throughout (owned reproducible cache, removable after
closure). Before implementation no rust/process crate or protected process gate
existed. Existing #1718 dependency audit is unrelated and not treated as passing.

Verified:
- cargo fmt --manifest-path rust/process/Cargo.toml --check
- cargo test --locked --manifest-path rust/process/Cargo.toml: 8 real-process tests
- cargo clippy --locked --manifest-path rust/process/Cargo.toml --all-targets -- -D warnings
- cargo clippy --locked --target x86_64-pc-windows-gnu --manifest-path rust/process/Cargo.toml --all-targets -- -D warnings

Real Linux proofs: repeated child/grandchild launch/stop/rebind, unrelated service
remains alive, exited leader's descendant/inherited output cleanup, abrupt owner
kill, bounded dual-stream flood, failed health teardown, collision refusal,
exclusive lease contention without ports, no inherited host synthetic secret,
invalid launch refusal and Send owner contract. The abrupt-owner fixture uses
private pipe custody; no persisted PID is termination authority.

Windows cross compilation/lint is source coverage, not native behavior. Native
Windows/Linux workflow, exact-source distinct review, normal required checks,
merge and integrated replay remain pending until recorded in the issue/PR.

Observed authoring corrections retained here: initial clippy rejected deliberate
orphan fixture waits/manual flattening, then large Request enum. Fixtures now
explicitly document intentional orphans under custodian subreaping; stream loops
flatten and Launch request is boxed. All listed checks passed after correction.

Limits: trusted Unix descendants must retain process group (no hostile setsid
sandbox); abrupt custodian SIGKILL on Unix requires safe R4 recovery. Preflight
ports are not atomic handoff reservations. Kernel uninterruptible teardown is
reported unconfirmed, never success. See README contract. No default adoption,
publication, production handover or GA claim.
