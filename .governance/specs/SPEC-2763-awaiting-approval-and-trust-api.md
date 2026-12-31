# SPEC-2763 — Awaiting approval, explicit auto-approve, and trust certificate API

## Intent
Prevent a service with an unapproved publisher certificate from starting silently, while
keeping the existing operator v2 certificate inventory and all existing routes unchanged.
Expose a structured, narrowly scoped trust API for certificate lifetime, service approval
state, publisher approval/revocation, and per-service insecure overrides. Any bypass of
publisher approval must be explicit, auditable, and scoped to one service or one explicit
`--auto-approve` request.

## Scope
In scope:
- Pre-start `awaiting_approval` state and refusal for `/api/services/{id}/start` (and
  `restart`) when a service has an unapproved publisher certificate and
  `allowInsecureExecution` is false.
- Explicit `autoApprove: true` on start/restart and launcher `--auto-approve` passing
  through to the gateway (default false; never silent).
- Structured endpoints under `/api/v1/trust/`:
  - `GET /api/v1/trust/certificates`
  - `GET /api/v1/trust/services`
  - `POST /api/v1/trust/services/{id}/approve`
  - `POST /api/v1/trust/publishers/{id}/revoke`
  - `POST /api/v1/trust/services/{id}/insecure`
- Structured audit events for approval, auto-approval, revocation, and insecure override.
- Positive and negative tests in `rust/api/tests/trust_approval.rs` and launcher parsing
  unit tests.

Out of scope:
- Changing `/api/operator/v2/certificates` (SPEC-2366) or any existing operator v2 route.
- Modifying trust material producers/consumers in `rust/catalog`, `rust/broker`, or
  `rust/core`.
- Cross-service insecure propagation.

## Requirements

### R1 — Pre-start awaiting approval
- `TRUST-2763-R1-001` When a service declares a publisher certificate that is not approved,
  and `allowInsecureExecution` is false, the service projection reports
  `approvalStatus: "awaiting_approval"`.
- `TRUST-2763-R1-002` Starting or restarting that service without approval returns HTTP 409
  with error/code `awaiting_approval` and message
  `publisher certificate requires operator approval or --auto-approve`.
- `TRUST-2763-R1-003` A service without publisher certificate metadata keeps existing
  behavior and is treated as approved.
- `TRUST-2763-R1-004` `allowInsecureExecution: true` on a single service reports
  `approvalStatus: "insecure_override"` and permits start for that service only.

### R2 — Explicit auto-approval
- `TRUST-2763-R2-001` `autoApprove: true` on start/restart (or launcher `--auto-approve`)
  approves a pending, non-expired, non-revoked publisher/service with
  `approvalMethod: "auto_approved"`.
- `TRUST-2763-R2-002` Auto-approval writes a structured audit event
  `trust.publisher.auto_approved`, transitions the service from `awaiting_approval` to
  `approved`, and allows start.
- `TRUST-2763-R2-003` Expired certificates return HTTP 409 `certificate_expired`; revoked
  publishers return HTTP 409 `publisher_revoked`. Neither may be auto-approved.
- `TRUST-2763-R2-004` The launcher `--auto-approve` flag defaults to false and is only
  true when explicitly passed to start/restart/serve flows.

### R3 — Trust & Certificates Expiry API
- `TRUST-2763-R3-001` `GET /api/v1/trust/certificates` returns
  `{ "certificates": [...] }` combining publisher certificates and vault TLS root/leaf
  certificates. Each row contains exactly: `id`, `name`, `displayName`, `kind`
  (`publisher` | `tls_root_ca` | `tls_leaf`), `namespace` (`trust/publishers` |
  `trust/tls`), `fingerprint`, `status` (`active` | `disabled` | `revoked` | `expired`),
  `validFrom`, `expiresAt`, `daysUntilExpiry` (signed i64, negative when expired),
  `expiryStatus` (`valid` | `expiring_soon` | `expired`; `expiring_soon` for 0..=30 days),
  `scope`, `approvalMethod`.
- `TRUST-2763-R3-002` `GET /api/v1/trust/services` returns `{ "services": [...] }` with
  exactly: `serviceId`, `approvalStatus` (`approved` | `awaiting_approval` |
  `insecure_override` | `revoked` | `expired`), `publisherId`, `keyId`,
  `certFingerprint`, `certExpiresAt`, `certExpiryStatus`, `allowInsecureExecution`,
  `allowInsecureUpdates`, `insecureWarning`.
- `TRUST-2763-R3-003` `POST /api/v1/trust/services/{id}/approve` accepts
  `{ "approvalMethod": "operator" | "auto_approved", "reason"?: string }`, refuses
  expired/revoked certificates with 409, records `trust.publisher.approved` or
  `trust.publisher.auto_approved`, and returns the updated service row plus audit event.
- `TRUST-2763-R3-004` `POST /api/v1/trust/publishers/{id}/revoke` revokes the publisher,
  updates services pinned to that publisher to `revoked` unless `allowInsecureExecution`
  is true, records `trust.publisher.revoked`, and returns updated rows plus audit event.
- `TRUST-2763-R3-005` `POST /api/v1/trust/services/{id}/insecure` sets
  `allowInsecureExecution` and/or `allowInsecureUpdates` for that single service only.
  Enabling either flag requires a non-empty `reason`. It records
  `trust.service.insecure_updated` and never affects another service.

### R4 — Authorization and input validation
- `TRUST-2763-R4-001` `Role::Anonymous` receives HTTP 401 `authentication_required`.
- `TRUST-2763-R4-002` Read endpoints allow `Admin`, `RuntimeAdmin`, `Observer`,
  `Lifecycle`, `Updates`, and `AuditReader`; other authenticated roles receive HTTP 403
  `permission_denied`.
- `TRUST-2763-R4-003` Mutations require `Admin` or `RuntimeAdmin`; approve also allows
  `Lifecycle`; other roles receive HTTP 403 `permission_denied`.
- `TRUST-2763-R4-004` Invalid paths/IDs, unknown fields, invalid approval methods, missing
  insecure reason, and malformed bodies return HTTP 400.

## Acceptance Criteria
- All R1-R4 behaviors are implemented in `rust/api/src/trust.rs` and wired through
  `rust/api/src/lib.rs` and `rust/api/src/bin/lasso-gateway.rs` without touching
  `/api/operator/v2/certificates` or any existing route semantics.
- Launcher accepts explicit `--auto-approve` (default false) and passes it to the gateway
  startup options.
- Documentation exists at `docs/security/trust-approval-and-expiry-api.md`.
- `cargo fmt --check`, `cargo test` in `rust/api` and `rust/launcher`, and clippy complete
  without warnings on changed crates.

## Tests and Evidence
- `rust/api/tests/trust_approval.rs` covers:
  - Positive: awaiting state, auto-approve transition and audit event, start allowed;
    certificate rows including publisher + TLS root/leaf with valid/expiring_soon/expired
    and signed `daysUntilExpiry`; service rows; approve, revoke, insecure toggle.
  - Negative: start refused without auto-approve (409 `awaiting_approval`); expired and
    revoked certs cannot be auto-approved; anonymous 401; unauthorized roles 403; invalid
    IDs and bodies 400; insecure toggle does not leak between services.
- `rust/api/src/trust.rs` unit tests cover X.509 PEM/DER validity extraction and expiry
  thresholds.
- `rust/launcher/src/runtime_commands.rs` unit tests cover `--auto-approve` default false
  and explicit true parsing.
- `rust/api/src/gateway_startup.rs` unit tests cover `--auto-approve` default false and
  explicit true parsing.

## Documentation Impact
- Add `docs/security/trust-approval-and-expiry-api.md`.
- Update launcher help text for `--auto-approve`.

## Verification
Run:
- `cargo fmt --all -- --check`
- `cargo test --manifest-path rust/api/Cargo.toml`
- `cargo test --manifest-path rust/launcher/Cargo.toml`
- `cargo clippy --manifest-path rust/api/Cargo.toml --all-targets -- -D warnings`
- `cargo clippy --manifest-path rust/launcher/Cargo.toml --all-targets -- -D warnings`

## Change Notes
- The trust API is additive; `/api/operator/v2/certificates` and existing routes are left
  untouched.
- Publisher/TLS certificate metadata is projected without exposing private keys, file
  paths, or raw certificate material.
- Trust mutations are held by the gateway owner process for the active runtime and
  surfaced consistently through the additive API.
