# Supervised native recovery doctor (#2416)

Development under #2379, #2248, #2415 and TUI #374; SPEC-2202 R4–R7.
Source contracts are the actual TypeScript doctor declaration/execution/history,
operator preview/execute/read/cancel routes, and actual typed client reader.

## Requirements

- DR1: Parse actual manifest-owned `doctor.enabled`, `steps`, `timeoutSeconds`
  and `failurePolicy`; each step selects its own command/args/cwd/env/timeout/
  failurePolicy. Validate bounded steps, bytes, duration and supported native
  executable inputs before granting execution. Reject unsupported declarations
  explicitly; never accept caller-supplied commands, paths or environments.
- DR2: Issue service-scoped doctor grants only after real native preflight.
  Bind actor, credential, definition, workspace generation/epoch, executable
  content and all resolved inputs. Generic operator preview and execute require
  the exact confirmation and service lifecycle/logs/read authority. Wrong role,
  changed declaration/file/source, expired confirmation and stale identity have
  no effect. Policy workers receive only bounded public source and request shape.
- DR3: Execute steps under an owned process task with bounded output, timeout,
  process-tree teardown and asynchronous cancellation. Preserve actual failure
  policy and distinguish success, failure, timeout, cancelled and uncertain
  process ownership. Never terminate an unrelated persisted PID or automatically
  retry an ambiguous task. Broker effect fences apply before launch and each
  subsequent effect when integrated with #2300.
- DR4: Persist intent before first launch and committed operation/history facts
  before reporting success. Durable read/replay never repeats an effect; after
  interrupted owner recovery, unfinished work is explicitly uncertain/cancelled
  according to proved custody. Failed persistence cannot expose uncommitted
  success on replay. Public history contains counts/status/phase/timestamps only,
  with no commands, parameters, raw output, environment, credentials or paths.
- DR5: Exercise actual generated local execution, success/block/warn/continue,
  timeout, cancellation, drift/refusal, restart/reopen and crash boundaries.
  Compare unchanged reference semantics and invoke the actual typed client.
  Preserve #2415's explicit missing doctor-history gap until actual integrated
  restart doctor behavior is proved; no invented empty success events.

## Ownership and dependencies

Own dedicated `rust/core/src/runtime/doctor.rs`, `rust/api/src/doctor*.rs`, native
tests and generated acceptance proofs. Sequence runtime/API/gateway/operation
wiring with #2340 (asynchronous task ownership), #2415 (read grants/history),
#2380 (durable operation receipts) and #2300 (Broker effect fences). Stage pending
dependencies only in disposable compositions, never modify another issue tree.
New branch comes from current develop; target `/tmp/sl-2416-target` is isolated.

No live service, host migration, arbitrary hook authority, release or deployment.
Unsupported interpreter/provider/privileged backends stay explicitly refused
unless separately proved within this contract. No implementation, passing proof,
client adoption or completion is claimed at the spec-first checkpoint.
