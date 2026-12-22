# R3 evidence record

Core #2188 / SPEC-2185 R3. Exact candidate and provider checks are recorded on the
PR and issue. This record describes the source acceptance run, not a release.

- Local host: Linux x86_64, 22 December 2026; rustc 1.99.0
  (b940084d7 2026-09-28), cargo 1.99.0 (5f94df478 2026-08-27).
- `CARGO_TARGET_DIR=/tmp/core-2188-target cargo test --locked --manifest-path
  rust/supervisor/Cargo.toml -- --nocapture`: four native integration tests,
  all pass; no skips. No library unit assertions or doctests claimed.
- Twenty replacements include ten actual killed engine processes and ten planned
  stops. The independent listener observer remains active across transitions.
  Stable worker identity/PID and stale mutation refusal are asserted.
- Faults: service readiness timeout, engine replacement readiness timeout,
  unavailable engine request, recovery, caller drop and worker control EOF.
- Unrelated disposable listener is still responsive after full owned shutdown.
  The stopped worker port can be rebound. Child cleanup observes exact handles,
  not process-name scans or PID lookup.
- `cargo run --locked --manifest-path rust/supervisor/Cargo.toml -- experiment`:
  ten replacements pass and explicit full shutdown reports listener closed.
- `cargo clippy --locked --manifest-path rust/supervisor/Cargo.toml --all-targets
  -- -D warnings`, `cargo fmt --check` and `git diff --check` pass.

During development, a single TCP read yielded an incomplete identity, correctly
failing the first proof. The probe now reads a bounded complete newline-terminated
response through EOF. A compile failure during readiness-cleanup editing was
corrected before the accepted run. Neither failed observation is a host failure
or a passing result. Windows native results must come from this candidate's
`Rust supervisor pilot` workflow; source portability is not execution evidence.
macOS, production process trees, persistent leases, reboot, real workspace
adoption and release qualification are not covered (see README).

Build outputs in /tmp/core-2188-target are owned disposable local artifacts,
retained through postmerge proof then removable by this issue owner. No service
process or listener is intended to survive a run. No live workspace is accessed.
