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
