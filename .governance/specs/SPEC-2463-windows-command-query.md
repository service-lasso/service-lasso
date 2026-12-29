# Windows descendant command query diagnosis and repair (#2463)

Active Development under SPEC-002 AC-4BH, #2458 W2 and #2379. #2226 remains
separate until direct evidence establishes a common cause.

## D1 · Actual boundary

Capture the two existing initial_tree_inspection startup failures from real
Windows: PR2445 run51937260988/job160579544557 (51 attempts/50 retries), and
run51936791437/job160578072206 (53/52), both last retry
descendant_command_partial_copy before health/finalization behavior. Linux does
not establish Windows correctness. Keep failure logs and their exact source.

## D2 · Read-only native probe

A qualification-only C# partial-class harness may use the identical production
inspector query code and held handles against a generated, actually owned
managed fixture. Capture each current attempt's closed query category, root vs
descendant subject, known executable class (launcher/target/consolehost/other),
held-handle exit category and same/cross/unknown architecture. Never emit PID,
path, command, raw native payload, credentials, arbitrary environment or unrelated
host identities. No raw public diagnostic contract extension, fake process
omission, caller-provided identity, signal, or production launcher authority.
The probe must neither replace nor satisfy the original managed-start guard.

## D3 · Correlation and budgets

Use real retained ChildProcess/enrollment hooks in a disposable test process.
Probe observations belong only to their actual handle/attempt. Preserve every
existing startup, readiness, shutdown and cleanup deadline and fail-closed
behavior; observing a transient failure does not permit release. Explicitly
report observer timing effects and unsupported host/tooling.

## R1 · Evidence-led repair and delivery

Choose the smallest native inspector/adapter repair only after actual Windows
evidence identifies a mechanism. Bind a deterministic regression to that defect,
then repeat both real callers, full ownership/lifecycle gates, and separate #2226
containment regression. Never discard an unreadable live descendant, use stale
command evidence, weaken ancestry/custody, extend deadlines or retry acceptance
failures away. If helper source changes, rebuild/verify shipped bytes through
existing Microsoft compiler provenance. Distinct review and required protected
CI/normal merge/postmerge closure remain required; a probe alone is not repair.

Current integration work uses fix/2463-windows-startup-integration from develop ac8e8fff in /tmp/ga2463-integration. The earlier worktree and branch remain preserved.
Own focused Windows native diagnosis/repair, tests and scoped workflow plus docs.
Shared primary/other worktrees and existing dist/node_modules are read-only.

## Diagnostic source checkpoint

The qualification-only partial class calls production ReadCommandLine unchanged
and emits only the five closed subject/image/query/held-state/architecture fields.
A real ChildProcess enrollment hook invokes it before the original native guard;
that observation neither replaces the guard nor admits a failed start. Twelve
independent generated starts stop at the first real failure; each owned runtime
settles before fixture removal. Native helper source/binary/provenance is unchanged.

The Node test parses and validates the exact closed schema. Local build and
syntax checks pass; Linux explicitly skips the Windows-only test (zero passed,
one skipped), which supplies no C# compilation or Windows proof. The existing
lifecycle workflow has a Windows diagnostic step before its unchanged complete
host gate. Actual hosted compilation, observations, mechanism diagnosis and repair
remain pending. Observer timing before the guard is explicitly reported; a pass
under observation would not demonstrate a production timing repair.


## Actual hosted diagnostic checkpoint

Approved workflow51946714465 completed at exact signed f1cfca98422efbc0fefb2f01d1620b8b8ec0372d.
Windows job160609234084 passed on Node22.24.0; the real Framework4.8 compiler
provenance/held-exit fixture checks passed. All12 generated starts succeeded
with mandatory positive root observations. Their closed root/descendant query
results were ok; descendant_command_partial_copy did not reproduce. The
unchanged complete Windows lifecycle lane passed201 tests with0 failures.
Linux job160609233836 also passed, with Windows-only observations skipped.
Durable job record: https://github.com/service-lasso/service-lasso/actions/runs/51946714465/job/160609234084. The historical local temporary log is unavailable in this session.

This proves hosted diagnostic compilation/execution and a clean observed run,
not an identified mechanism or production repair. Observer-before-guard timing
remains explicit. Historical W1/W2 failures, actual caller coverage, independent
production regression and protected delivery remain open under R1. No native
inspector, custody policy, startup budget or acceptance assertion was changed.


## Additional real caller evidence

PR2453 Windows job160663929259, run51964148955 at signed
de988504b91ab57c86391e0d26b6a73e5230d5e2 failed the original
process-ownership.test.js:2355 managed output-stream-close case. The closed
receipt records stabilized_tree_inspection at20 attempts/19 retries and53/52,
both last-retry descendant_command_partial_copy, followed by the original
stream-close-service enrollment-and-containment error. This is W2 native
snapshot/query-class evidence on another unchanged caller, rather than evidence
that closing streams is itself the cause. Durable job record: https://github.com/service-lasso/service-lasso/actions/runs/51964148955/job/160663929259. The historical local temporary log is unavailable in this session. Coordinator retains2453's separate client
assertion correction/rerun; no duplicate job retry is submitted by this owner.
The passing12-observation diagnostic does not resolve this historical failure.

## D4 · Exact API caller diagnostic cohort

PR2532 source37a810ab Windows job160871922700 (run52029392816) failed
initial API start in the restart-containment fixture before installing its
restart failure hook:409 rather than200,30.75s,51attempts/50retries,
descendant_command_partial_copy. The terminal attempt had a spawned helper but
no observed exit/stdio/result; the historical retry does not justify attaching
a stale per-attempt receipt. Durable job record: https://github.com/service-lasso/service-lasso/actions/runs/52029392816/job/160871922700. The historical local temporary log is unavailable in this session.
The independent Linux provider tests passed; no provider execution was involved.

Extend the existing twelve generated direct-start observations with a separate
six-start actual HTTP API cohort matching that failing caller's installed/configured
fixture and ordinary confirmed start request. Use the same original enrollment
hook and unchanged native query probe, requiring a positive root observation on
each successful start. Preserve the original full process-ownership restart
containment test and all deadlines/assertions. The cohort is diagnostic only:
no restart hook injection, custody grant, retry of a failed iteration, helper
source change or claimed production repair. Stop the actual API and all managed
owners before deleting a successful fixture; retain failed fixtures and their
closed observations. Observer-before-guard timing remains explicit.

## D5 · Current reconciliation

Historical diagnostic workflow 52064933595 passed at b23b940d on Windows and Linux; it did not identify the intermittent mechanism. Subsequent Windows failures in jobs 162295144459 and 162319090229 retain the same classification. Reuse only the scoped diagnostic harness on current develop, observe generated owned fixtures, and retain the original acceptance gates. Do not infer a repair from successful observed starts.

## Boundary correction

One history-search command inadvertently included all local refs, contrary to the development branch boundary. Its output is excluded from evidence and decisions. Subsequent history inspection is restricted to explicit origin/develop and this issue branch. No branch was fetched, compared, based, merged, or targeted from the prohibited ref.

## D6 · Same-attempt qualification observer

If the pre-guard probe remains clean, a separate qualification-only helper may
be compiled from a mechanically transformed copy of the exact candidate C#
source: wrap only its command query at the original call site, recording closed
subject, image class, query category, held-handle state and architecture from
the same held handle and actual query. The generated helper runs exclusively in
an isolated test build against generated owned fixtures. The production guard
still consumes its original output and exit status; no cached query, omitted
live member, changed budget or admission path is allowed. Observer I/O is
best-effort, errors must not affect the guard, and observations cannot authorize
control. Validate the complete closed schema before retaining any output, never
retain command lines, paths, process IDs or unrelated identities, and restore
all test build artifacts and environment in cleanup. Describe the observer's
possible timing effects; an observed pass is not a repair. The helper is a test
artifact, not a replacement shipped binary. Any subsequent shipped native
change still requires the official compiler/provenance path and exact native
acceptance.

Each helper invocation groups its query rows in a private random local file;
only validated groups without file identifiers may be emitted. Grouping ties a
row to the helper that made the query, not to a particular lifecycle phase or
terminal caller failure. On all exits remove the observation directory, including
unvalidated files, and preserve only the validated closed output.

## D7 · Actual dependency-provider preparation

The #2708 failure occurred at `provider_start` after the test's real install and
config requests. The original API cohort starts from written installed/configured
state, so it does not reproduce that preceding caller sequence. Extend the
same-attempt cohort with six independent generated dependency-provider fixtures
using the original install, config and confirmed start requests in order. Check
all three response statuses, stop on the first failure, retain no extra process
material, and clean only settled owned fixtures. The cohort remains diagnostic;
its helper is instrumented and passing cannot replace the unchanged original
caller or repair the retained failure.

## D8 · Bare executable caller

Job 162399796533 in run 52488613020 failed initial inspection in the original
Windows bare executable / artifact ESM fixture. Add six independent generated
fixtures that reproduce that caller's bare Node manifest, ESM marker and the
original marker/launcher distinction. Keep the same startup deadline, stop at
first failure, emit only validated closed query observations and clean only
settled owned fixtures. This remains an instrumented diagnostic, not a
replacement for the unchanged original ownership test.

## D9 · Original named callers under qualification observer

After D7/D8 complete without reproducing partial copy, execute the unchanged
original named dependency-provider test and Windows bare-executable test in
separate test-runner processes, with the same qualification-only transformed
helper on generated owned fixtures. Run each repeatedly in a bounded cohort,
stopping at the first failed original test. Require exactly one matching test to
pass in each process; preserve all original assertions and deadlines. Capture
child output privately and discard it after extracting only closed test outcome
and validated grouped query rows. Restore helper bytes and environment, remove
unvalidated observations even on failure, and retain no command, path, PID or
raw child output. Instrumentation may change timing; successes do not qualify a
repair, while any refusal remains a failure and must not be retried away.

Each D9 result records the elapsed time of the bounded original-test process
and identifies that process as the observation phase. Classify a completed
passing test, a completed failed test and an unobserved result separately; a
spawn error, signal or incomplete outcome cannot become a pass. Do not infer a
more precise lifecycle phase from invocation grouping.

D9's test runner uses a narrow reporter that discards test stdout, stderr and
error details and emits only the allowlisted named test's closed pass/fail
outcome. Missing or malformed reporter output is unobserved. This prevents raw
child output from being collected by the parent diagnostic process.

The outer original-test process has a 180-second qualification bound, above its
unchanged product deadlines. A timeout, signal or spawn error is unobserved and
stops the cohort. Forced test-runner termination may prevent its fixture cleanup;
therefore retain the owned diagnostic directory and report that custody is not
proved until the disposable hosted runner is destroyed. Never report that path
as a passing observation or use it to justify process control on another host.

Run 52497739285 job 162411532520 reached the unchanged original-caller
step, but its first provider test process completed in 53 ms with no reporter
record and no query groups. This is unobserved, not an original-test failure or
pass. One bounded harness correction passes the reporter as a file URL so its
Windows drive path is a valid ESM module specifier; the missing output does not
itself prove that module resolution was the cause. Preserve the failed run and
all original deadlines and privacy controls.

## D10 · Reporter startup isolation

A second run (52499365636 / 162417031686) returned the same first-provider
unobserved signature in 54 ms after the reporter URL correction; the change was
not sufficient evidence of a cause. Before invoking original callers, run a
generated no-op test with the same exact selected name, Node arguments and
closed reporter. Report only its closed status and elapsed time, stopping on
failure. The reporter may distinguish a failure event at the selected test from
a failure event at the test-file boundary, without emitting names, errors,
output, paths or process identities. A missing reporter record remains
unobserved. This is a bounded new experiment to distinguish CLI/reporter startup
from original-file loading, not a repeated acceptance attempt or product repair.

Local Node 22 reproduction established that an outer `node --test` supplies
`NODE_TEST_CONTEXT` and an inherited nested test runner produced no reporter
record; removing that variable from the child-only environment yielded the
original named provider test's closed passing record. D10 must remove only this
test-runner context variable from its child processes and verify the generated
preflight under the actual outer test runner. This explains the local signature;
Windows causality remains unproven until native execution. Product runtime,
test assertions and all deadlines remain unchanged.

## D11 · Original serial suite and selected owned fixture

Job 162399764324 ran the original 12-file lifecycle command with
`--test-concurrency=1`; its closed partial-copy receipt appeared after the
`API restart persists stopped state when ordinary replacement enrollment fails`
subtest was reported, with no terminal result. Its preceding fixture activity is
absent from the isolated D9 tests. Run the unchanged suite file list and serial
concurrency in a separate qualification process. The reporter emits only closed
suite and selected-test phase outcomes; stdout, stderr, paths and error details
are discarded. Do not use its result as the uninstrumented lifecycle gate.

For privacy the qualification helper must emit no query observations unless a
child-only flag is active. A mechanically transformed temporary copy of the
original `process-ownership.test.js` sets that flag only around the named
generated restart fixture and restores it in an outer finally. Node test files
use separate processes, so a worker exit cannot propagate the flag to another
file. All original statements, assertions, deadlines, order and other fixtures
remain present. The helper must never omit or substitute production evidence:
the flag affects only qualification logging. A forced test-process termination
is unobserved with custody unproved. Query groups may remain incomplete due to
instrumentation and helper timing and do not grant custody. Restore original
test and dist-helper bytes and remove raw/unvalidated observation files in
cleanup. The suite is executed once, stops on an outer diagnostic bound and
retains any failed or unobserved result; it is not an acceptance retry or a
repair claim.
The serial observation runs in its own Windows job with the same 15-minute job
limit and original checkout, Node, install, build and provenance steps. Its
extra qualification setup consumes part of that same limit; it cannot extend
the original job's time budget. A job cancellation is unobserved, not pass.
To retain observations if the hosted job is cancelled, the parent drains
complete, schema-validated query rows and closed reporter phases while the suite
runs. It assigns an arbitrary per-run invocation ordinal without exposing the
private file name or a process identity. Incomplete or invalid rows never emit;
missing later output remains unobserved. Polling and qualification I/O may
change timing and cannot establish a production fix.

Run 52505363184 job 162437494076 failed before the serial suite because its
transform regression expected LF fragments against a CRLF Windows checkout.
The test oracle must use the input's actual newline convention and separately
verify both LF and CRLF. The original failed job remains failed; no selected
fixture or native query observation occurred in that serial job.

The D11 serial observer job 162440013619 in run 52506096614 completed the
original serial sequence with 201 passes and no failures. Eight selected-fixture
rows across three helper groups were `ok`, observed 206395–206902 ms after suite
process launch. The reporter delivered both selected-start and selected-pass
records at 209372 ms, demonstrating buffered event delivery: those values are
reporter delivery timestamps, not precise fixture phase boundaries. Name this
field accordingly. This instrumented pass does not resolve the retained failure
or establish a mechanism.

## D12 · The two original callers in their own serial suite contexts

Historical job 160579544557 at 476ff0e5 failed the healthchecks API test during
initial tree inspection (51 attempts / 50 retries); its terminal helper had not
exited or completed. Job 160578072206 at 3aa36878 failed the direct finalizer
fixture's initial startup (53 / 52); its terminal helper exited and closed stdio
but had not completed the result. Neither retained an attempt-matched
held-handle/architecture pair. Both selected test bodies are byte-identical
(modulo line endings) to current develop. D9's provider and bare tests are
other callers; D11 observed a later restart fixture, although it ran the serial
lifecycle suite. None supplied query observations for these two originals.

Run each once in its original distinct suite context with unchanged assertions,
file arguments, ordering, concurrency and 15-minute job limit. The health case
uses the lifecycle process-tree job's 12 files and original provenance step.
The finalizer case uses Runtime generation lanes' `--test-concurrency=1
--test-force-exit` process-ownership and registry-runtime-state files; the
original log entered process-ownership first and reported the target at ordinal
59. Do not equate the two job contexts. Each generated fixture alone enables
its process-local qualification observer; stream validated closed query rows
and reporter delivery events with a fixed caller label. Preserve earlier tests,
original startup/cleanup budgets, privacy, no cached evidence and all control
and custody gates. A timeout, missing/incomplete row or incomplete original test
is unobserved. These instrumented jobs do not replace uninstrumented gates and
cannot themselves establish a repair.

For D12, a completed suite with no selected-start/terminal phase or no successful
root observation is unobserved, not failed or passed. Only a complete selected
phase and observed root permit classification of the original suite result.
Do not directly kill the test runner: that does not prove descendant drainage.
Invalid observation stops streaming; the suite may finish naturally under the
existing 15-minute hosted job bound. Retain the private owned test checkout,
helper and observations on every outcome until the dedicated disposable runner
is torn down. Do not upload raw state or claim that runner teardown proves a
process-tree drain. A forced job cancellation may prevent a terminal result.
A manual `original-cases` workflow selection runs only these two diagnostic jobs
so prior successful cohorts are not repeated. Pull-request runs retain all
existing original and diagnostic jobs; this selection is never an acceptance
or protected-check bypass.
Query-row timestamps are parent observation delivery times after filesystem
polling, not native query execution timestamps; label them accordingly. A row
may be delivered after a buffered selected-pass reporter event without implying
that its query occurred after the test completed.

## D13 · Failure-only qualification observer

D12's per-success synchronous file writes and poller can perturb the same race
being studied. Neither D12 success nor its selected phase delivery timestamps
exclude the intermittent defect. The historical last-retry category belongs to
an earlier completed retry: each terminal helper result was incomplete, so no
held-handle or architecture receipt may be attached to that terminal attempt.

For a distinct original-caller diagnostic, compile a test-only mechanically
transformed copy of the exact native source. Leave successful command-query
calls and their path untouched. Only after the original invalid-operation catch
has rejected confirmed exit, and only for the existing root/descendant
`command_partial_copy` exit code, record closed image class, held-handle state,
architecture and subject for that actual still-held handle. Logging errors may
never change the original exception or guard. The selected generated fixture's
process-local flag remains the sole observation authority. Perform a separate
controlled-fault preflight against an actual self-owned helper handle: a normal
successful native inspection must create no observation and a deliberately
injected failure code must produce one valid closed observation. This preflight
is instrumentation proof only, never native defect reproduction. Record the
qualification build's exact hash and preflight result, and preserve the original
serial suite contexts, deadlines, closed output and hosted-runner retention.
A successful suite with no captured failure is `failure_not_observed`, not
proof that no failure occurred or that the observer caught every possible event.
D13 reports the completed original suite result separately from its failure
observation: the suite may pass with zero rows, while failure observation is
`not_observed` and never inferred absent. A partial or invalid sidecar is
`unobserved`. Unlike D12, D13 does not require a successful root-query row,
because producing one would require instrumenting a successful query. Watch the
private directory for changes and drain only on a failure-side write, with a
final drain at process close; no periodic successful-query I/O is introduced.
The controlled preflight exercises the observer directly and does not prove
that a future actual failure reaches it.

## D14 · Natural root-exit fixture recurrence

At #2719 head `9c4e8d8d`, Windows lifecycle job 162566323891's later
attempt failed test 99, `managed Windows enrollment rejects and contains a root
that exits during initial tree capture`: the initial inspection hit a deadline
before its intended post-release root-exit hook. It recorded 54 attempts / 53
retries and last retry `descendant_command_partial_copy`; the terminal helper
had spawned but had not exited, closed stdio or completed its result. No
terminal held-handle/architecture receipt can be inferred. The selected fixture,
preceding lifecycle test files, all JavaScript runtime sources and native
inspector source/binary are unchanged between that head and the owned manual
branch; a later test-file change does not precede the selected fixture.

Use the reviewed manual-only adapter observer for this one generated fixture in
the unchanged 12-file lifecycle suite and serial order. Keep the shipped helper
and native source byte-identical to the dispatched tracked head. Emit only
closed same-attempt completed failure and separate terminal progress metadata;
phase is passed at the actual supervisor call, never inferred from order.
Unobserved, invalid, lost or late events remain unobserved. Nonblocking async
writes may still affect event-loop timing and cannot establish causation. The
manual-only scope skips unrelated prior diagnostic variants and does not add a
PR gate; original uninstrumented checks, deadlines and custody remain separate.
