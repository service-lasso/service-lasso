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
- `Schedule::Once`, positive millisecond `Interval`, and UTC minute cron
  `* * * * *` / `*/N * * * *` (N divides 60) are supported. Cron registration
  requires an aligned first due slot. Other cron/timezone inputs are rejected.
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
- Recurrences queue one deterministic next slot after terminal completion.
  A crash between terminal commit and enqueue is repaired at the next tick.
  Catch-up is bounded to one effect per tick and occurrences never overlap.
  Failure still advances an interval; no implicit retry of the failed effect.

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
