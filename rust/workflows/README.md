# Native workflow registry and planning (#2216)

SPEC-2202 R5 / #2207. This standalone locked Rust library consumes reviewed
`DiscoveredService` JSON records. It does not load manifests from disk or grant
execution authority.

- `build_registry(&[Value], generated_at)` returns the actual managed registry
  metadata, normalized endpoint steps and per-entry SHA-256 digest. The injected
  timestamp is returned unchanged. Missing optional properties stay omitted.
  Entries use en-US ICU collation, matching the default Node reference runners.
  Digests use JavaScript number formatting and UTF-16 property ordering.
- `plan_action(service, action_id, parameters)` returns typed `PlannedAction` /
  `PlannedStep` values. It validates enabled state, references, unique step IDs,
  payload schema types/required/properties/additionalProperties, run policies,
  cycles, 32 levels, 256 expanded actions and 64 KiB parameters per node.
- Conditions have no approved native evaluator and return `unsupported_condition`.
  Every plan has `executable: false`; `execute` always returns
  `unsupported_action`. Commands, handlers and built-ins are never executed.
  Planning success cannot replace gateway authentication, permissions,
  confirmation, lifecycle checks, cancellation, auditing or scheduling.

Malformed input returns structured `PlanError { code, message }`. Registry input
is an already-reviewed manifest boundary, not a replacement manifest validator.
The fixture binary is a bounded stdin/stdout development transport only.

Proofs:

```sh
cargo fmt --manifest-path rust/workflows/Cargo.toml --check
cargo test --locked --manifest-path rust/workflows/Cargo.toml
npm ci
npm run build
node rust/workflows/tests/reference-compatibility.mjs rust/workflows/target/debug/workflow-fixture
```

The differential test imports the actual compiled TypeScript registry. It compares
real repository manifests and synthetic ordering, disabled-service/schedule,
normalization, URL encoding, number and Unicode checksum cases. Native Linux and
Windows CI run the same tests. No live services, credentials or release changes
are needed. Gateway integration and all execution/scheduling remain #2207.

## Managed execution and scheduling (#2246)

`automation::Engine::open(directory)` takes a nonblocking OS file lease. New Unix ledger directories/files use 0700/0600; existing non-private or
hardlinked Unix leaves are rejected. Windows ACL isolation remains the caller's
responsibility. The
directory must be private, policy-owned and protected from hostile concurrent
filesystem replacement. Known redirected paths are rejected; this API is not an
untrusted-path sandbox. A synced temporary ledger is atomically replaced and
Unix directory metadata is synced. Windows native tests cover process restart;
Windows power-loss durability is not claimed. An incomplete `.next` file cannot
supersede the last committed ledger. Corrupt/version-mismatched ledgers fail
closed; ledger plans are revalidated on open. Maximum 1,024 retained occurrences
and 16 MiB ledger; admission reserves per-task/per-run headroom for bounded
ASCII error identifiers, terminal state and family tombstones; capacity exhaustion prevents new submissions/recurrences, records
`schedule_capacity` / `schedule_byte_capacity` in `schedule_error` on affected terminal runs and preserves execution/cancellation
of previously accepted runs. Reclaiming capacity requires caller-managed
retention/migration rather than silently deleting idempotency history.

- `submit(key, service, action_id, parameters, due_at_ms, Schedule)` binds the
  complete request to an idempotency key. Changed requests conflict. Due time and
  interval use caller-supplied UTC milliseconds; no wall clock or sleeping thread.
- `Schedule::Once`, positive millisecond `Interval`, and five- or six-field calendar
  `Cron` with an explicit embedded IANA timezone are supported. Cron registration
  requires an actual first due occurrence. CAL-1 in SPEC-2279 supersedes the
  original uniform UTC subset; see calendar and explicit policy semantics below.
- `tick(now_ms, executor)` performs at most one leaf effect, with current
  authorization for every node, including workflow containers, on every tick.
  `ActionExecutor` belongs to the gateway: it must enforce permissions,
  confirmation, service lifecycle and bounded native capabilities. The engine
  never interprets a manifest command. Each effect is claimed durably first.
- `cancel(id)` durably cancels all active occurrences in that schedule family,
  including between workflow steps. Family tombstones also survive a missing
  queued successor at the terminal-commit boundary. A synchronous native call must finish or
  implement its own cancellation/deadline before the next tick can intervene.
- Success-dependent siblings skip after failure; `always` cleanup still runs.
  Restart marks an interrupted claimed effect failed and does not replay it.
  This is at-most-once attempt semantics: effects interrupted before completion
  need explicit operator reconciliation. It does not claim exactly-once effects.
- Legacy `submit` recurrences queue a deterministic next slot after terminal
  completion. A crash between terminal commit and enqueue is repaired at the next
  tick. Legacy catch-up remains bounded to one effect per tick without overlap.
  Its record behavior never implicitly retries failed effects. Opted-in native
  policy submissions use the extended semantics below.

The old `execute(plan)` remains an explicit denial: planning alone grants no
capability. Gateway API wiring is separate #2251. No background scheduling runs
unless the native gateway explicitly drives `tick` with an authorized executor.

Automated no-Node proof (also run before Node setup on Linux/Windows CI):

```sh
cargo test --locked --manifest-path rust/workflows/Cargo.toml --test automation
```

This uses real isolated filesystem append effects and a subprocess exiting after
its effect under empty PATH. It proves controlled UTC cron due slots, durable
restart/deduplication/cancellation, policy denial/revocation, failure/always
cleanup, OS lease release on process death, no replay of uncertain effects,
corruption refusal and incomplete temporary-file recovery. It is native library
proof, not gateway/client parity or live workspace acceptance.

## Calendar and explicit native policies (#2279)

`calendar::next` and `calendar::matches` use reviewed `croner` parsing and
embedded `chrono-tz` IANA data, never host local time. Five fields or six with leading seconds support ranges,
lists, steps, names and parser calendar extensions, with Vixie day-of-month/week
OR behavior. Year fields, macros and unknown zones fail visibly. A next
search is bounded to eight calendar years and 2,881 wall candidates; expressions
are at most 128 bytes and parser year limits apply. Gaps are skipped. Repeated
local wall times use the earlier UTC instant once, including after reopen.
Irregular steps such as `*/7` follow actual calendar slots rather than a constant
seven-minute interval. Existing Interval semantics remain unchanged.

`submit_with_policy(..., Policy)` explicitly binds concurrency/failure policy to
the request fingerprint. Historical `submit` fingerprints and absent policy
remain compatible; no stored family is silently upgraded. The first successful
policy-aware admission writes ledger schema v2. New readers support v1/v2 and
reject policy state mislabeled v1. Old v1 readers refuse v2, preserving deadlines
and preventing premature retries. There is no automatic downgrade or permission
to strip policy fields for rollback; lifecycle/version rollback reconciliation
is tracked by #2287. `tests/ledger_versions.rs` compiles the complete immutable
v1 automation reader from develop 7dfc7197 under its original schema/guard and
proves two-way v1 identity/effects and fail-closed v2 refusal. The fixture uses
the unchanged shared planner plus identical error/text helpers; it is a bounded
historical reader fixture, never a second runtime implementation. `skip-if-running`
records overlapping due slots for the same service/action as skipped.
`allow-parallel` progresses active workflows fairly between ticks while keeping
every native leaf call serialized under the one owner. It does not execute
multiple native calls simultaneously. `record` advances after failure;
`disable-schedule` persists family disable and skips queued successors.

`retry` allows at most three attempts per task, one minute apart, only when both
the action declares `retrySafe: true` and the executor's `retry_safe_failure`
attests a definite safe failure. That trait method defaults to false. Claimed
ambiguous/crashed effects and authorization failures never retry. Attempt count
and retry deadline persist, successful siblings stay succeeded, and pending
retries do not permit always-cleanup to run prematurely. Cancellation still
cancels the whole queued family. These are native policy choices, since the
TypeScript registry exposes failure policy without implementing those semantics.

The native tests add actual isolated append effects across timezone/DST reopen,
clock reversal, overlap, retry/exhaustion/opt-in denial, disable/cancel and abrupt
process death with PATH empty. `tests/calendar.rs` provides direct calendar
expectations; `tests/policies.rs` verifies effects and durable state. Gateway
integration is sequenced after #2251 and remains required for complete #2279
closure. Dagu execution and broader service-action/client parity are not implied.

Six-field schedules use a leading seconds field and start at the current
second or the next matching slot. They do not inherit minute catch-up.
The previous five-field reader cannot resume these journals. Preserve the
original before enabling a new recurrence. The current 1,024-run or 16 MiB
ledger cap applies to all families. High-frequency sustained use remains
unqualified under #2422.

### Recurring history retention (#2422)

A leased ledger retains the original request, its idempotency key and the
latest occurrence of each schedule. Once more than 32 generated occurrences
accumulate in one family, the engine can retire a contiguous prefix of successful
or skipped occurrences, retaining the latest eight. At 1,016 rows or 8 MiB it
can reduce that window to the newest occurrence. Failed, interrupted, active
and manual records stay in the ledger. They can still exhaust capacity, which
remains visible through the existing schedule and submission errors.

Only retirement publishes version 3. Each retired family records the last
retired due instant. The reader checks each following occurrence in order
before use. The next ID advances beyond the maximum retained ID. Retired
occurrence IDs no longer resolve, while the original request still replays
and its ID cancels the family. Older readers must refuse version 3. Retain a
compatible snapshot and verify reader admission before any rollback (#2425).
