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

Isolated fix/2463-windows-command-query starts at develop5668cd22 in wt/core-2463.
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
