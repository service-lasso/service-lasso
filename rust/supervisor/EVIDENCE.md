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

## SPEC-2194 R2 / #2196 real-engine continuation

Local Linux proofs on 23 December 2026 use the actual #2195 supervised engine
and this crate's recovery executable. The four original native ownership tests
remain unchanged and pass. `real_recovery.py` directly passes external validated-pidfd SIGKILL
recovery, successful distinct-inventory activation, malformed-snapshot and
incompatible-executable rollback to the immediately prior healthy inventory,
stale crash denial, partial-client bound, authenticated read-only stable proxy,
three failed-start exhaustion, failed fallback, control EOF and unrelated-worker
safety. The independent service observer recorded 257 successful probes without
a loss before intentional shutdown. The final candidate SHA and exact hosted
Linux/Windows runs are recorded in the issue/PR; no Windows execution is claimed
from Linux. The workflow compiles and exercises both real binaries on each host.

Retain failed author-proof observations: the first Python driver shadowed its
HTTP module and then used the wrong response envelope key; these were driver
failures. Its initial independent observer also continued into intentional full
shutdown, correctly seeing refusal/reset; the observation interval now ends
before explicit teardown. These failures are not represented as runtime passes.
`cargo test --locked`, clippy with warnings denied, fmt and diff checks pass.
Build artifacts `/tmp/2196-target` belong to this issue owner; preserve through
postmerge verification then remove only the owned disposable build directory.
No live workspace, production service or release was accessed.

Native proof custody: Linux validates the exact executable and supervisor PPid
after opening a pidfd, then signals that retained kernel handle. Windows uses
the private crash command and the runtime-owned Child handle; no Windows external
kill claim is made. Transition test delay is 300 ms for stable 503 observation.

The failed-restart proof also adds a 3500 ms controlled delay to each failed
start, explicitly requiring exhaustion after the ten-second rolling window has
expired (observed within the 10–18 second bound). This directly tests the
independent consecutive-failure cap; a frequency-only budget would retry forever
in this case. The strengthened Linux run passes all four real scenario groups.
