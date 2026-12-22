# SPEC-2202 R3 evidence

Development #2205; source reference develop d4d02cef. All executions use explicit
owned fixture binaries and temporary ports/lease files. No live workspace state.

Local Linux 7.0.0-48-generic, rustc 1.99.0 (b940084d7 2026-09-28), cargo 1.99.0.
CARGO_TARGET_DIR=/tmp/sl2205 throughout (owned reproducible cache, removable after
closure). Before implementation no rust/process crate or protected process gate
existed. Existing #1718 dependency audit is unrelated and not treated as passing.

Verified:
- cargo fmt --manifest-path rust/process/Cargo.toml --check
- cargo test --locked --manifest-path rust/process/Cargo.toml: 11 real-process tests (10 cross-platform plus Linux custodian-death case)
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

Distinct review correction: a timed-out status could leave a delayed reply eligible
for the next request. All channel/parse/deadline failures now permanently poison
the owner and close its input. A real adversarial custodian delays a reply beyond
five seconds; later status and repeated stop calls must fail even after it exits.
Linux nine tests and both native-source lint targets re-pass on corrected source.
Self-review also replaced capped Unix descendant reaping and direct-child-only
Windows teardown with full subreaper/job completion before lease release. Signal
state prevents numerical PGID reuse after leader reap. Parent reporting remains
bounded and explicitly unconfirmed if native teardown cannot complete.

Post-review API check removed public raw Tree/Child access. The OS custody module
is private to the companion binary; only OwnedService is public ownership. This
prevents library callers from reaping a Unix leader ahead of group teardown.

Coordinator integration review requested durable fail-closed portless recovery.
The service lease now syncs a nonempty dirty marker before any launch and clears
it only after full verified tree teardown. Added failed-health and Drop clearing
proofs, plus Linux fixture that kills only its creator custodian and then exits
itself; the stale marker must remain and refuse portless relaunch after lock
release. No orphan service is adopted or killed using saved PIDs. Linux 11 tests,
formatting and Linux/Windows source clippy pass after this change.

Native Windows first run 51116752733/job157851391312 at 9931cc9d INVALIDATED:
8/10 pass; tree_restart_and_unrelated_safety exited before readiness and
abrupt_owner_death_cleans_tree timed out. Direct health, floods, lease, inherited
output and failure tests passed. Do not treat cross compilation as native proof.
Next bounded diagnostic: explicitly supply Windows SystemRoot in trusted fixture
launch maps (still cleared host environment), add delayed nested-child fixture
with bounded synthetic-only stdout/stderr/exit diagnostics. No timeout extension
or assertion removal. Linux12 and both source clippy targets pass; whether this
addresses Windows failure remains pending native replay.

Native Linux docs-sync replay 51121633328/job157868506015 at02b5cd38
INVALIDATED only delayed_nested_fixture_reports_sanitized_launch_evidence:
preflight immediately returned AddrInUse (11/12 passed). Free ephemeral fixture
ports were released before launch while other network tests allocated concurrently.
Network tests now hold one shared isolation mutex for their entire scenario;
within-scenario concurrent unrelated owners and lease contention remain unchanged.
No assertion, service deadline or negative control is removed or retried away.
Linux12 and both source clippy targets pass after fixture isolation correction.

Final deadline review found that read_exact with a per-read socket timeout could
renew the health budget on partial progress. Probe now carries one absolute
Instant deadline through connect and all reads. Owned local partial-response
regression proves partial progress cannot renew that budget. Prior native12/11
successes remain recorded but do not qualify changed probe bytes. Linux13 and
Linux/Windows source clippy pass on corrected source; fresh gates required.

Standalone probe validation now reuses the LaunchSpec health bounds before any
network access and requires a positive budget <=30 seconds. Empty identity,
non-loopback target and invalid budget cases are rejected locally. Final local
count14 Linux tests; Windows source all-target clippy still passes. Fresh native
Windows/Linux and required full-suite gates apply to the corrected source.

The same deadline correction now fences start() itself: late-but-valid health
cannot bypass startup_timeout_ms, and launch/status waits use its remaining
budget. New actual health-late fixture verifies rejection plus listener cleanup.
Local Linux15 tests and both source all-target clippy targets pass. Fresh current
head hosted native/full gates remain required; no earlier green source qualifies
these changed bytes.

Windows handle audit added GetProcessIdOfThread validation on the actual opened
thread handle before ResumeThread; the preceding ToolHelp snapshot identifier
alone is not authority. Same native happy path, no foreign-thread operation.
Linux15 and Linux/Windows source all-target clippy pass. Fresh hosted gates bind
the exact successor; previous green runs remain distinct.

Distinct reviewer caught missing query access on the new Windows thread handle
check before acceptance. OpenThread now requests THREAD_QUERY_LIMITED_INFORMATION
as well as THREAD_SUSPEND_RESUME. This follows the documented GetProcessIdOfThread
handle-rights contract: https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-getprocessidofthread
Real Windows execution is required for the successor before landing; cross
compilation alone does not verify handle access behavior.

Native7b09 Windows ownership/query-rights job passed. Linux job157898987760
failed only diagnostic preflight AddrInUse again (14/15 passed), despite network
serialization. Prior root-cause claim was incomplete: non-network tests still
forked concurrently. A controlled owned socket/fork proof produced
{"cloexec":true,"bind_while_fork_copy_alive":98,"bind_after_child_exit":"ok"}.
CLOEXEC applies at exec; a concurrent fork temporarily retains the descriptor.
All fixture allocation/spawning tests now share one scope mutex; explicit
within-scenario unrelated services and contention remain concurrent. No retry,
timeout extension or assertion removal. The exact local ancestry check also
failed after adoption landed, so this correction includes current develop sync.

Fixture-scope rename first produced E0425 from one stale NETWORK_TESTS identifier.
No runtime tests executed in that failed compile. The shell incorrectly continued
to push that authoring commit; the checked successor corrects the identifier and
uses stop-on-error verification before its signed push. Failure retained here.

The first corrected local run then revealed one duplicate scope acquisition in
the partial-health test (its local use statement had preceded the old guard).
It deadlocked locally, was interrupted through the owned exec session with no
fixture processes left, and was not pushed. Guard insertion is now explicit
one-per-test (15 scopes for 15 tests), then full fail-fast checks rerun.
