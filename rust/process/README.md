# lasso-process

SPEC-2202 R3 / #2205. Opt-in native custody library, companion custodian and
owned disposable acceptance fixtures. No live workspace adoption or publication.

`OwnedService::start(&absolute_custodian_path, LaunchSpec)` launches the trusted
companion using private parent pipes. `OwnedService` is Send and belongs in the
supervisor actor, not the replaceable Core engine. `status()` returns bounded
stdout/stderr tails, dropped-byte counts, informational PID and observed liveness.
`stop()` is idempotent; Drop closes custody. No API accepts a persisted PID or
attaches to an existing process. Restart means stop then a new launch. Generation,
policy, durable reconciliation, scheduling and restart limits belong to R4.

LaunchSpec requires explicit trusted executable/argv/cwd/environment. It does not
validate catalog signatures or authorize arbitrary API commands. Environment
is cleared and only the supplied map reaches the service. Policy must explicitly
supply required OS variables such as SystemRoot/PATH and select the trusted custodian. Only pass the spec over its private
pipe. Do not log it. The companion's stdout is exclusively bounded JSON frames;
service stdout and stderr are independently drained into fixed-capacity tails.
Logs are raw potentially sensitive bytes for authorized callers, never public API
projections. Memory per stream is limited to 64 KiB, each pipe read to 4 KiB,
protocol frames to 1 MiB. Overflow drops oldest bytes without blocking children.

Startup checks all requested numeric loopback ports by held binds, then releases
them before spawn. This detects collisions, not a portable atomic reservation
transfer. A racing bind can make the child fail. For network services require a
health response identity specific to the intended service, not bare TCP connect.
The expected nonempty prefix is bounded to 4 KiB; each startup probe has one absolute 50 ms
budget across connection and all partial reads within the finite launch deadline. A trusted service could spoof another
trusted service's response: this is readiness observation, not cryptographic
listener ownership. R4 reconciles durable port allocations. Without health the
result proves observed process liveness only. Early exit or health timeout tears
down the entire owned group/job before returning a startup failure.

Windows creates the service suspended, assigns it to a non-breakaway kill-on-close
Job Object and resumes its primary thread only after assignment succeeds and the opened
thread handle is verified to belong to the retained child. Failure
kills/waits the still-suspended child. Closing or terminating the job stops all
assigned descendants, including after the original service exits. Assignment
failure under a restrictive outer job fails closed. Native Windows CI is required;
cross compilation is only source coverage.

Unix launches a fresh process group and retains the original unreaped child until
group termination. WNOWAIT observations avoid reusing a leader PID/PGID as control
authority; cleanup signals only that pinned group, then reaps the leader. Trusted
children and grandchildren that retain the inherited process group are covered,
even when the leader exits or descendants inherit output. Deliberate setsid or
setpgid escape is outside this unprivileged group contract. This is not a sandbox
for hostile executables. A stronger hostile-code contract requires delegated
cgroups or another separately approved native containment facility. No /proc PID
scan or unverified descendant adoption occurs.

Abrupt **supervisor** death closes the private command pipe; the custodian observes
EOF and kills its tree. Normal engine replacement does not close this pipe. On
Windows abrupt custodian death also closes its job. Unix abrupt custodian SIGKILL,
OS failure and escaped groups require explicit R4 safe recovery and are not
claimed contained. Do not use a bare saved PID for that recovery.

The parent bounds each protocol response and custodian exit wait to five seconds.
A timeout reports retained/unconfirmed custody, never successful teardown. Kernel
uninterruptible waits cannot be given a finite OS termination guarantee. The
custodian continues its cleanup if the reporting parent drops its pipe. R4 must
retain the failure state and deny conflicting starts until reconciled.

Run `cargo test --locked --manifest-path rust/process/Cargo.toml` on native Linux
and Windows. Tests spawn only the explicit fixture binary: real child/grandchild
listeners, repeat restart, leader exit with inherited output, unrelated listener
survival, output floods, wrong health, collision and abrupt parent kill. All ports
are ephemeral fixture allocations; no installed service or workspace is touched.

Optional `LaunchSpec.lease_path` names a stable absolute regular file in a trusted
state directory. Before spawn the custodian takes a nonblocking exclusive OS lock
and holds the file through tree teardown. Contention refuses launch even without
ports. Never unlink or replace this file during use. Unix rejects symlink leaves,
foreign owners and multiple hardlinks; Windows rejects reparse leaves. The parent
policy must guarantee directory identity/containment (including ancestor paths).
The lock carries no PID authority or durable generation; R4 owns those records.

Any transport, malformed frame or reply deadline failure permanently poisons the
owner and closes its command pipe. Delayed replies cannot become authority for a
later request. Even if the custodian subsequently exits, repeated stop calls keep
reporting unconfirmed teardown after poisoning. R4 must reconcile safely.

The lease is also a fail-closed dirty marker. Under its exclusive lock the file
must be empty; the custodian writes and syncs a nonempty marker before spawn.
Only confirmed complete tree termination truncates and syncs it empty, including
Drop and failed readiness cleanup. Abrupt custodian death leaves it nonempty even
when the OS lock releases. Future launches refuse that service regardless of
ports. R4 must perform explicit safe reconciliation; marker/PID text never grants
termination authority. A failed spawn or marker write may conservatively require
reconciliation even when no service launched. Do not automatically delete or
reset this marker. Unix also syncs the containing directory before spawning.

Standalone `probe` applies the same nonempty bounded loopback identity validation
before network access and accepts only a positive total budget of at most 30 seconds.

The startup deadline begins before custodian creation. Launch/status replies and
each health probe share its remaining budget; a valid identity arriving after
that deadline is rejected. Cleanup has its separate bounded reporting budget.

Snapshots also contain an optional private window of complete timestamped
lines. This supplements the existing raw rings. Each stream has an 8 KiB
assembly limit. A malformed or oversized line suppresses that stream for
the rest of the run because it may contain a partial secret marker. The
combined window retains at most 256 events and 64 KiB of estimated encoded
events. Sequence follows observation by the custodian. No cross-pipe write
ordering is inferred. Rotation increments a drop counter. Output still
requires the supervisor's operator redaction before display or search.

`OwnedService::run_task_output` provides private finite-task bytes for a trusted
native owner. It returns only after zero exit, owned-tree teardown, EOF of both
capture readers and custodian exit. Any read failure, truncation, timeout or
uncertain teardown returns no bytes. The output container implements neither
Debug nor Serialize. Keep its stdout/stderr away from public logs and durable
receipts. The explicit private FinishTask operation requires the matching bundled
custodian; it has no fallback to an incomplete status snapshot. Existing
run_task and stop behavior remains supported. Reader drain has a bounded two
second grace after tree teardown, inside the ordinary bounded custody request.

`task::OwnedTask::start` validates a finite task and launches an owned controller.
The supervisor retains that handle across HTTP disconnects. `poll` never blocks;
`request_cancel` only requests cancellation. A terminal outcome becomes available
once, after confirmed descendant cleanup, both output pipes reaching EOF and a
successful custodian exit. `Completion::Exited` requires checking the observed
exit code; a signal has no fabricated numeric code. Pre-launch cancellation or
timeout has no PID. Launch/protocol/cleanup ambiguity remains a typed failure,
never a confirmed timeout or permission to retry an effect.

Terminal output remains bounded and private, without `Debug` or `Serialize`.
Only an authorized redactor may consume its byte accessors; dropped-byte metadata
and `output_complete` distinguish complete output from a retained tail.
`OwnedService::stop_snapshot` similarly returns a final private snapshot once;
`stop` remains the idempotent compatibility wrapper.

Private `Window.counts` records cumulative source totals before eviction or text
suppression. Per-stream `lines` counts nonempty LF-delimited rows, removing one CR
immediately before LF; `records` counts every LF, including blank rows. Both count
a final nonempty fragment once at confirmed EOF. Each total is bounded to the
JavaScript safe integer range; overflow or read failure clears completeness.
Consumers must check completeness, terminal EOF and any combined-sum bound.
Missing counters and PTY counters remain unavailable. Counters contain no text.

`TerminalOutcome::timing()` returns controller wall-clock observations and a
monotonic elapsed duration recorded after cleanup, before publication. It excludes
actor polling and thread scheduling delay, and includes launch/run/cleanup. Wall
fields can be absent for an invalid host clock; ambiguity errors provide no
terminal timestamps.
