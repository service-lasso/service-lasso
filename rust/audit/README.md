# Native audit byte planner

SPEC-2202 R5 / #2234. `lasso-audit` is a pure library; it never opens files,
locks a store, generates identifiers, reads clocks, or performs authorization.
The supervisor must lock the store, read **all files in reference-store order**,
call the planner, then append the returned bytes durably before releasing its lock.
Do not reuse a plan after changing the supplied bytes. Date bucket selection,
crash consistency, file ownership and API redaction remain supervisor obligations.

`verify_jsonl(&str)` validates the supported store records and returns events.
An empty input is a valid empty chain. `plan_append(&str, serde_json::Value)`
returns `AppendPlan { event, line }`. `line: None` is an exact payload replay;
contradictory IDs or a corrupt existing chain fail. The returned line includes
any separator required after an unterminated final record. Never replace existing
bytes or treat a parse error as an empty store.

Required normalized input: `id`, UTC `timestamp` in YYYY-MM-DDTHH:mm:ss.sssZ form,
`source`, `action`, `actor`, `outcome` (success/failure), HTTP `statusCode` (100–599),
`summary`, `reason` (string/null), `correlationId`, `relatedRevisionId` (string/null),
`chainId`. Optional string fields: `subject`, `serviceId`, `method`, `routeTemplate`.
Optional `metadata` must be an object. No chain fields or unknown fields are
accepted in append input. Caller generates deterministic event/correlation IDs
and timestamp; no implicit defaults. Service IDs beginning `@` are supported.

The bounded supported canonicalization subset is intentionally narrower than
arbitrary JavaScript objects: metadata keys match `[a-z][a-z0-9]*` (max 64 bytes),
unsafe reference keys are forbidden recursively, and numbers are exact integers
within ±(2^53−1). Objects/arrays support nested safe metadata to depth 8; max 64
object members and 256 array entries. Other key collation or floating point
encodings fail explicitly. Strings retain Unicode and standard JSON escaping.
Unknown schema fields fail explicitly. Record padding accepts only JSON whitespace
(space, tab and CR around LF-separated records); other padding is rejected.
Raw line bounds apply before trimming. Limits: 8MiB input, 4096 events,
64KiB line, and 4096 bytes per required string. Diagnostics contain fixed error
classifications only. Hashes provide reference compatibility and tamper evidence,
not signatures or an authenticity boundary.

Proofs: `cargo test --locked --manifest-path rust/audit/Cargo.toml`, then build
`audit-fixture`, `npm ci && npm run build`, and run
`node rust/audit/tests/reference-compatibility.mjs <audit-fixture path>`.
The bridge operates on stdin/stdout only. Tests use disposable synthetic stores
and the actual TypeScript writer/verifier, with 128-event runtime and scoped
service chains, exact replay, reference extension of native bytes, and rejection.
The `Rust audit interoperability` workflow runs those proofs on Linux and Windows.
