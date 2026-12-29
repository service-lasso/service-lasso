# SPEC-2318 — Durable native lifetime metrics

Active Development; #2318 under #2316 / #2248 / #2289 and SPEC-2202 R4/R5.
Own runtime/metrics.rs, tests and narrow lifecycle persistence hooks. Process
source metadata and API projection integration are coordinated with the active runtime and gateway owners.

## Contract and compatibility

- MET-1: Runtime::metrics_snapshot(serviceId) returns a closed reference-shaped
  projection or a source-unavailable error (API503). Unknown lifetime counters
  never become zero. Reads do not initialize or persist the producer. Initialize
  only during the first real approved native persistence effect (lifecycle,
  configuration, claim or trusted producer write) in demonstrably pristine native
  ownership; prior lifecycle state without metrics is unknown. A trusted
  NEW-root initializer calls runtime::metrics::fresh_metrics_document(&Workspace)
  at generation0 with an empty snapshot, combining service-metrics-v1 pristine
  marker, Broker origin and Inbox factory results atomically. The marker is exactly
  {version:1,state:"pristine"}, containing no epoch/counters. Initial commitments
  prove the closed pre-effect vector; unknown documents or prior unfenced Saved
  cannot establish pristine ownership merely through key presence. Read-only
  origin enrollment never promotes the marker to initialized metrics.
- MET-2: Own a versioned service-metrics-v1 document and opaque counter epoch.
  Commit it atomically with lifecycle state. Populate optional Saved.metricsEpoch
  only upon producer initialization, so previous deny_unknown_fields Core readers
  refuse initialized newer state. Validate matching epoch, schema, service IDs,
  safe integer bounds and capacity. Preserve missing/corrupt/incompatible evidence;
  never rewrite an unknown source into an initialized empty ledger.
- MET-3: A reset is unsupported in this slice. The epoch starts at validated native
  initialization; graceful reopen retains it. An older reader requires restoration
  of an actual pre-migration snapshot. The isolated rollback proof preserves both
  snapshots and does not authorize dropping accepted live writes or service data.
  Record the boundary in #2287; full migration qualification remains open.

- MET-4: Distinguish paired pristine/unblocked source from unavailable or corrupt
  source using closed read-only predicates. Check producer readiness before row
  collection, including an empty inventory. Only genuine pristine source maps to
  producer_uninitialized; missing/corrupt/interrupted source maps to
  source_unavailable. No read, confirmation preflight, idle receipt retirement or
  graceful read-only shutdown initializes the producer.
- MET-5: The first authorized command/workflow native claim initializes metrics in
  the same durable lifecycle/producer transaction before effects. This creates a
  valid empty service ledger without attributing private one-shot command output
  or launches to supervised-service counters. Preserve both actions and metrics
  epochs in direct lifecycle writers such as operation receipt retention.
  Producer admission/capacity failure must precede command owner/claim mutation;
  retrying a denied first claim cannot return an uncommitted Running record.
  Trusted Inbox observations/transitions deny Fresh before mutation, preflight a
  bounded temporary source, and co-initialize only for a valid changed write.
  Invalid, duplicate and no-op requests cannot promote metrics or leave an
  uncommitted Inbox change when metrics admission fails.

## Accounting

- COUNT-1: Count observed actual process launches, supervisory stops, zero-code
  exits, abnormal exits/crashes and explicit/automatic restart transitions once.
  Include dependency recovery. Replayed durable operations cannot increment counts
  twice. Reserve durable intent before process effects and co-commit terminal
  accounting with lifecycle completion. Ambiguous launch/termination/recovery
  makes required source unavailable instead of guessing a count or termination.
  A supervisory stop is counted at the observed action boundary: the primary was
  live immediately before a successful owned group/job termination dispatch,
  the final primary status matches that dispatch, and complete custody release
  is confirmed. This is not a claim about a unique signal sender. Accepted
  ESRCH is not successful dispatch. Windows job teardown uses a dedicated bounded
  termination marker, distinct from ordinary exit code 1. Preserve an already
  observed natural exit or crash, and refuse missing or ambiguous stop witnesses
  rather than guessing.
- TIME-1: Use monotonic observed ownership intervals for current/terminal durations.
  Persist terminal and cumulative completed durations; wall timestamps are only
  informational. Hard owner death cannot manufacture a terminal time from wall
  clock gaps. Mark incomplete sources unavailable. Metrics polling must not mutate
  lifecycle revision or invalidate operator confirmations.
- LOG-1: Consume actual source-side non-text counters before bounded output window
  eviction, including final counters after authoritative teardown/drain. Match
  nonempty LF/CRLF-separated stdout/stderr lines, counting a final nonempty EOF
  fragment once. Never reconstruct lost counts from retained tails. Counter
  overflow/drop/incomplete source fails closed. Persist counts across graceful
  owner restart; keep archive fields null until an actual archive source exists.

## Projection

- DTO-1: Agree fields with #2316: process running/pid, informational startedAt and
  finishedAt, current/last/total durations, launch/stop/exit/crash/restart counts,
  lastTermination; logs.current combinedEntries/stdoutLines/stderrLines.
  Command/provider/providerServiceId and all log paths are null. Archive count and
  maxArchives remain null when unsupported. Optional closed provenance identifies
  native epoch and duration basis. Every integer must be <=9007199254740991.
  Validate/redact before policy IPC; never expose raw output, commands, paths,
  inputs or secrets. Unknown required count sources return503.

## Proof and delivery

- PROOF-1: Controlled fixture exit requests publish complete contents atomically
  before the service reads them, so a partial request cannot simulate a crash.
  Generated real services emit nonzero output and undergo actual stop,
  ordinary exit, crash, explicit restart and dependency recovery. Test initialized
  empty and populated state, supervisor/API restart, lost acknowledgements/replay,
  crash boundaries, source/capacity/corruption/incompatibility refusal and legacy
  unknown history. Freeze the previous reader to prove refusal; restore an isolated
  pre-migration snapshot and prove previous-reader recovery without live adoption.
- PROOF-2: Exercise authenticated observer/Admin metrics reads with exact counts,
  safe provenance and redaction through the real gateway on Linux and Windows.
  Keep pure ledger tests, process-source proof and hosted native proof distinct.
  Distinct review, required checks, normal develop merge and exact postmerge proof
  precede closure. No release, deployment or live workspace authority is implied.

- PROOF-3: On a genuinely enrolled generated Broker root, prove paired pristine
  state survives idle retirement and guarded SDK preflight unchanged; then prove
  first guarded lifecycle, first terminal command and first asynchronous workflow
  initialize/co-commit the producer. Guarded replay cannot duplicate a launch.
  Hard owner loss must preserve the epoch and mark interrupted service accounting
  unavailable through independent gateway restart. A dependency and dependent
  must each undergo an actual crash/restart with durable counters; this metrics
  slice does not add dependency-outage quiescing semantics.

- PROOF-4: Fresh trusted Inbox observation/transition calls refuse without any
  persisted change. On an actual enrolled paired-pristine root, the first valid
  trusted producer observation co-commits a known-zero service epoch with its Inbox
  fact; a subsequent real item transition and independent restart retain both.
  Invalid/no-op requests and oversized first-write capacity failures preserve
  source state. A controlled trusted callback proves writer ordering only, without
  claiming automatic security-event pipeline coverage.

### PROOF-3 integration checkpoint

The staged adapter and metrics-live harness require the process terminal
snapshot from #2309, protected setup and fixture from #2300, and owner contracts
from #2340/#2348, which remain open. Wire command and workflow claims only after
the corresponding runtime fields and commit paths land; do not claim those proofs
until then. Exercise actual output and final EOF, clean exit, explicit
restart, dependency and worker crashes, then interrupt only the owned fixture
gateway. Require the original epoch and an unavailable interrupted row following
reopen. Include #2402 so an explicitly stopped one-shot cannot suppress later
autostart. Coverage in a composed build is not installed-client qualification.

### Windows proof dependency

PROOF-2 remains required on Windows. The generated protected controller currently
uses a Unix-domain Broker socket, unix-uid binding and process.getuid(), while
the trusted callback example accepts only a unix: target. A Windows producer
proof is tracked by #2696 (related #2409) and needs the corresponding genuine
named-pipe enrollment/identity fixture and Windows-aware callback and
previous-reader process handling. Linux generated
proof or Windows ledger unit tests do not satisfy this gate.

### Native Windows protected producer acceptance (#2696)

- WIN-1: Run the generated protected producer journey on native Windows using
  the actual pinned Broker, workspace-derived named pipe and current user SID;
  preserve its enrollment and peer identity checks and existing Linux cases.
- WIN-2: Demonstrate pristine refusal, audited first login, capacity and
  unavailable-source refusal without effects, actual launch and stop counts,
  restart, trusted Inbox callback, and interruption handling. Keep fixture
  teardown bounded and credentials and private paths out of public receipts.
- WIN-3: Build the frozen previous gateway and custodian from the documented
  predecessor and prove refusal of newer persisted state, full snapshot restore,
  prior-reader startup, and restoration of the newer bytes on native Windows.
- WIN-4: Require the native Windows CI job and retain host, exact source, results,
  and failures independently of Linux, installed and release qualification.
  No production trust, workspace adoption, catalog or release changes are implied.
