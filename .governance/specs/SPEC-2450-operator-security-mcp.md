# SPEC-2450 · Native operator security and MCP metadata collections

Active Development under #2450, #2248/#2249 and SPEC-2202 R5/R7. No installed
default, release publication, remote account, authentication or policy expansion.

## S1 · Security source and rows

Implement the existing `projectAdminSecurity` row vocabulary from
`src/server/operator-v2-admin-projections.ts`. Consume trusted native runtime
identity-policy status, never manifest values, raw credentials, headers or caller
claims. Project only the eight policy booleans, recognized current actor kind and
its effective known permission catalogue, built-in group templates, permission
labels/markers and recognized provider kinds. Do not infer provider readiness,
assignments, broker setup or successful external authentication. Unknown or
incomplete source is unavailable, not a guessed false/ready state. Native token
mode uses its actual admitted policy; broader authentication modes remain
explicitly unsupported until their owner supplies authoritative status.

## S2 · MCP source and rows

Implement the existing `projectAdminMcp` status/tool/resource/resource-template
vocabulary. Derive disabled/read-only/guarded state from the actual validated
server enrollment and availability. Enumerate only descriptors returned by the
actual native MCP classifier for enabled profiles, preserving stable order and
unique names. Durable/guarded availability requires the corresponding admitted
owner; enrollment or descriptor declarations alone never establish readiness.
Rows contain names and stable row IDs only, no schemas, values, URIs with private
paths, credentials, actor IDs, hashes or environment. Disabled mode has one
status row. Unknown, contradictory or unsafe enabled sources return unavailable.
Native descriptor subsets remain classified under #2249; do not advertise
missing reference operations or claim full MCP parity.

## S3 · Authorization, frozen pages and bounds

Consume the shared #2449 actor-bound page owner, coordinated with #2451. Current
route, role, browser session, Host/Origin and scope authorization precedes every
page/cache access. Preserve its maximum 25 rows, malformed/duplicate query
refusal, actor/route/epoch/catalog binding, expiry and stable frozen readback.
Use no-store responses. Producers are pure `Option<Vec<Value>>`: unavailable
source maps to 503 at the facade, never a placeholder successful collection.
Bound each row to 8192 encoded bytes, the snapshot to 4096 rows/4 MiB, and expose
only the closed field vocabulary accepted by the unchanged Go client.

## S4 · Proof and integration

Compare exact projected rows with the actual TypeScript projector and exercise
the unchanged Go decoders. Cover native disabled/read-only/guarded profiles,
missing/unsafe source, permission variants and redaction. Then exercise the real
Rust HTTP owner using isolated synthetic credentials and actual Rust client
probes: full-page traversal, frozen readback, other actor/session/route, expired
and malformed cursors, missing credentials, role denial, browser authentication
and Host/Origin failures. Negative requests leave source state unchanged.
Record supported and unavailable states separately. Source-only producer proof
cannot substitute for the required real facade/client journey.
CI builds the consuming Rust probe and unchanged Go API readers from exact TUI
commit `de74c86cf9784d27cfc64a269b63fae579daf10f`, verifies its source HEAD and
Go API tree `96591a739f81251272eaa02edd166d3527c0893a`, and builds the TypeScript
reference from the exact checked-out Core candidate. The probe binary digest is
computed after its locked source build and verified by the HTTP controller.
These are generated Linux qualification fixtures; no installed or physical
Windows metadata-client claim follows from that lane.

## Ownership and dependencies

Own `rust/api/src/operator_security.rs`, `operator_mcp.rs`, their focused tests,
reference/client probes and this issue's governance evidence. Keep shared facade,
query dispatcher and paging edits sequenced with the coordinator after #2449;
#2451 owns other metadata producers. Preserve existing integration tests and
current authentication boundaries. All delivery targets develop through a
signed, distinctly reviewed PR and required natural checks. Record physical
platform and dependency gaps before claiming issue completion.
