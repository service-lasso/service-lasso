# SPEC-2280 — Native action run response contracts

Status: active Development; issue #2280; parents #2202 / #2207; follows #2251.

## Agreed behavior

Preserve synchronous terminal responses for reference command runs. Expose
asynchronous workflow admission at a separate explicit endpoint under a versioned contract, rather
than presenting pending work as a successful terminal command run. #2278 owns
execution and payload custody; #2279 owns calendar/policy scheduling.

## Requirements

- RESP-1: Inventory unchanged Admin/CLI/TUI/MCP/SDK callers and bind route,
  method, HTTP status and response fields to src/runtime/actions/runs.ts and
  server action routes. POST command response contains ok/serviceId/actionId,
  terminal run and message, reflecting actual exit or timeout. GET preserves
  action filtering and persisted reconnect semantics.
- RESP-2: Terminal command DTO includes run identity, service/action identity,
  status, timestamps, duration, exit code/signal, message and metadata. Keep
  params, payload source/reference/allowlisted metadata distinct. Public command
  and log references require redacted safe projections; never expose raw secret
  env/args/payload or private absolute paths solely to match a reference shape.
  Any deliberate difference must have explicit client and specification evidence.
- RESP-3: The separate `/api/workflows/v1/runs` admission endpoint explicitly identifies asynchronous
  pending/running/terminal/cancelled/uncertain states. Preserve identity-scoped
  replay, confirmation, current owner authorization and cancellation/recovery.
  Prior persisted workflow records retain their interpretation; no silent ledger
  rewrite or fake terminal outcome. Agree any on-disk version boundary before
  adding execution metadata to the shared engine.
- RESP-4: Closed request parsing rejects malformed/unknown/unsupported fields
  before effects; server-authenticated actor remains authoritative. Never trust
  an actor supplied in the request to determine authorization or custody.
- PROOF-1: Automated real endpoints and unchanged client fixtures compare command
  success/failure/timeout, workflow admission/progression/cancellation, persisted
  reconnect and duplicate prevention, denial and redaction. A declaration fixture
  or TypeScript compile alone does not prove execution. Linux and Windows must
  run a controller with absolute bin dir and fail nonzero on drift.

## Sequencing

Develop DTO/parser and differential client fixtures in isolated modules first.
Shared scheduled route wiring follows actual #2251 merge; terminal command
integration depends on #2278 executor contract. Maintain explicit unsupported
handler/Dagu/provider and unbound commandline cases. No live adoption, release,
deployment or broader parity claim is authorized by this specification.
