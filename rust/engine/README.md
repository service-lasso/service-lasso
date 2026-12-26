# Native read-only engine prototype

Development experiment for #2187, SPEC-2185 R2/R4. Production Core remains
TypeScript. This executable never installs services, launches children, opens a
workspace or writes runtime state. Cargo and JavaScript are build/comparison
requirements, not runtime requirements of the resulting binary.

```
cargo build --locked --manifest-path rust/engine/Cargo.toml
rust/engine/target/debug/lasso-engine-prototype plan < snapshot.json
LASSO_PROTOTYPE_TOKEN=fixture-only rust/engine/target/debug/lasso-engine-prototype serve snapshot.json
```

`serve` prints a JSON object containing its numeric loopback `api` URL on an
OS-assigned ephemeral port. Point the existing Rust TUI at that URL and select
an environment variable containing the same synthetic token. Protected requests
require `x-service-lasso-admin-token`. Stop the foreground server with Ctrl-C.
No discovery file or token is written. Do not use real credentials or workspace
exports. Authentication credentials are accepted only through the environment.

## Supervised mode (SPEC-2194 R1, #2195)

A trusted parent may launch `supervised SNAPSHOT GENERATION` with a piped stdin
and `LASSO_PROTOTYPE_TOKEN` in the environment. GENERATION is a positive decimal
u64. The sanitized snapshot and token must validate before readiness. The one
stdout JSON line contains exactly `api`, `mode: "supervised"`, numeric
`generation`, and the actual process `pid`. No token is printed.

Authenticated `GET /__lasso/health` returns exactly `{generation,pid,ready:true}`;
unauthenticated reads deny identity and non-GET requests are denied. Ordinary
`serve` has no health identity. Operator projections are unchanged. Closing the
parent's stdin pipe ends the process naturally, including while a client holds
an incomplete request; other stdin bytes are ignored. The parent must retain
its child handle and pipe rather than adopting a PID. Readiness identifies this
snapshot process only, not a production Core service or its dependencies.

## Snapshot contract v1

Input is one UTF-8 JSON object, at most 4 MiB and 1,000 unique services:

```json
{"schemaVersion":"service-lasso-rust-snapshot.v1","services":[{"id":"database","name":"Database","provides":{"db":"2.0"}},{"id":"web","name":"Web","requires":{"db":">=1"},"artifact":{"platforms":{"linux-x64":{"assetName":"fixture.tar.gz"}}}}],"platform":"linux","arch":"x64","serviceId":"web","providerServiceId":"database","changedEndpointIds":["api"]}
```

Services are sanitized manifest objects. Include only planning metadata and
synthetic endpoint selectors needed for the test. Never supply secrets, command
payloads for execution, real environment values, logs or live workspace files.
`artifact.platforms` selects exact OS/architecture, then OS, then default.
Disabled services remain graph nodes but cannot satisfy provider requirements.

The five unconditional output fields are `nodes`, `edges`,
`globalStartupOrder`, `globalShutdownOrder` and `platforms`. Each contains
`{"ok": value}` or `{"error": "reference error text"}` independently. Edges
point from dependency to consumer. `serviceId` adds `serviceDependencies`,
`startupOrder` (dependencies only) and `reverseDependencies`.
`providerServiceId` adds `endpointCutoverImpact`. Changed endpoint identifiers
are trimmed, deduplicated and sorted. See `rust/compat` for exact oracle fixtures.
Invalid schemas, duplicate identities and oversized inputs fail with nonzero
exit instead of emitting a partial result.

## Operator projections and limits

GET discovery, reconciliation-context, services, graph and stack-runtime are
supported. The immutable snapshot has no real process observations: installation,
configuration, running state, health and updates are honestly `unknown`; uptime,
restart counts and workspace operations are null. Disabled intent is projected.
Only overview and graph capabilities are advertised. All non-GET requests are
405; unauthenticated requests are 401; unsupported routes are 404. Pagination
uses snapshot-local offsets. Graph fragments contain at most 16 incoming edges.

The server binds only `127.0.0.1:0`; no remote bind option exists. Headers are
bounded to 16 KiB, header reading has an absolute two-second deadline and writes have two-second timeouts, responses are
bounded to 256 KiB. It handles one request at a time and is unsuitable for
production or denial-of-service resistance. The reconciliation bindings are
synthetic prototype values, not durable workspace identities. No lifecycle,
logs, detail, installation, mutation, event or workspace compatibility is claimed.

Planning permits Unicode identifiers and uses compiled ICU root collation for
reference `localeCompare` fields; ordinal fields use UTF-16 ordering. Arbitrary
host locales, ICU-version differences and malformed manifest semantics beyond
the versioned sanitized fixtures remain unqualified. The existing TUI uses a
portable ASCII service-ID contract; serving a Unicode-ID snapshot is rejected.

## Verification

```
cargo test --locked --manifest-path rust/engine/Cargo.toml
cargo fmt --check --manifest-path rust/engine/Cargo.toml
node rust/compat/runner.mjs -- /absolute/path/lasso-engine-prototype plan
node rust/compat/benchmark.mjs -- /absolute/path/lasso-engine-prototype plan
```

Native tests exercise dependency failures, disabled providers, platform
boundaries and actual loopback authentication, pagination, graph direction and
write denial, encoded service IDs and a slow partial-header deadline with a disposable server. The separately owned external harness
compares the actual TypeScript implementation. Existing TUI and three-platform
qualification are separate integration evidence; passing these tests does not
qualify production migration, process ownership, releases or updates.
