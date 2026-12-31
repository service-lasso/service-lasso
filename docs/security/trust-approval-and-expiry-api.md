---
title: Trust approval and certificate expiry API
slug: /security/trust-approval-and-expiry-api
---

# Trust approval and certificate expiry API

This page documents the additive v1 trust API and the explicit approval boundary for
services with publisher certificates. It complements, and does not replace, the existing
operator v2 certificate inventory at `GET /api/operator/v2/certificates` (SPEC-2366).

No private key material, filesystem path, or raw certificate body is returned by these
endpoints.

## Authentication and authorization

All endpoints require an authenticated caller.

- Anonymous callers receive `401 authentication_required`.
- Read endpoints (`GET`) allow `Admin`, `RuntimeAdmin`, `Observer`, `Lifecycle`,
  `Updates`, and `AuditReader`.
- Mutations allow `Admin` and `RuntimeAdmin`. Approval also allows `Lifecycle`.
- Other authenticated roles receive `403 permission_denied`.
- Invalid JSON, invalid service/publisher IDs, unknown body fields, and invalid approval
  methods return `400`.

## Awaiting approval before start

A service that declares a publisher certificate is projected as:

| Certificate state | `approvalStatus` | Start behavior |
| --- | --- | --- |
| Approved | `approved` | Allowed |
| Unapproved, `allowInsecureExecution` false | `awaiting_approval` | Refused with 409 |
| Expired | `expired` | Refused with 409 |
| Publisher revoked | `revoked` | Refused with 409 |
| `allowInsecureExecution` true | `insecure_override` | Allowed for that service only |

Services without publisher certificate metadata keep the existing behavior and are
treated as approved.

Starting or restarting an `awaiting_approval` service through
`POST /api/services/{id}/start` or `POST /api/services/{id}/restart` returns:

```json
{
  "error": "awaiting_approval",
  "code": "awaiting_approval",
  "message": "publisher certificate requires operator approval or --auto-approve"
}
```

The response status is `409`. Expired certificates return `409 certificate_expired`;
revoked publishers return `409 publisher_revoked`.

## Explicit `--auto-approve`

Approval is never implied. A caller may explicitly approve a pending, non-expired,
non-revoked publisher certificate by:

- sending `POST /api/services/{id}/start` with
  `{"confirm":true,"autoApprove":true}`, or
- using the launcher flag `--auto-approve` with `start`, `restart`, or `serve`.

The launcher flag defaults to `false`. Omitting it leaves pending services in
`awaiting_approval`; passing it explicitly approves eligible pending certificates with
`approvalMethod: "auto_approved"` and records a `trust.publisher.auto_approved` audit
event.

Expired or revoked certificates are never auto-approved. They continue to fail with
`certificate_expired` or `publisher_revoked`.

## Endpoints

### `GET /api/v1/trust/certificates`

Returns publisher certificates and vault TLS root/leaf certificates:

```json
{
  "certificates": [
    {
      "id": "publisher-a",
      "name": "Publisher A",
      "displayName": "Publisher A",
      "kind": "publisher",
      "namespace": "trust/publishers",
      "fingerprint": "<sha256-hex>",
      "status": "active",
      "validFrom": "2026-01-01T00:00:00.000Z",
      "expiresAt": "2026-12-31T00:00:00.000Z",
      "daysUntilExpiry": 45,
      "expiryStatus": "valid",
      "scope": "publisher",
      "approvalMethod": "operator"
    }
  ]
}
```

Row fields:

- `kind`: `publisher`, `tls_root_ca`, or `tls_leaf`.
- `namespace`: `trust/publishers` or `trust/tls`.
- `status`: `active`, `disabled`, `revoked`, or `expired`.
- `daysUntilExpiry`: signed integer; negative once `expiresAt` is in the past.
- `expiryStatus`:
  - `expired` when expired;
  - `expiring_soon` when remaining lifetime is `0..=30` days;
  - `valid` when more than 30 days remain.
- `approvalMethod`: approval method for publisher certificates (`operator`,
  `auto_approved`) or `system` for vault TLS certificates; null when not approved.

### `GET /api/v1/trust/services`

Returns the trust projection for each service:

```json
{
  "services": [
    {
      "serviceId": "demo",
      "approvalStatus": "awaiting_approval",
      "publisherId": "publisher-a",
      "keyId": "key-1",
      "certFingerprint": "<sha256-hex>",
      "certExpiresAt": "2026-12-31T00:00:00.000Z",
      "certExpiryStatus": "valid",
      "allowInsecureExecution": false,
      "allowInsecureUpdates": false,
      "insecureWarning": null
    }
  ]
}
```

`approvalStatus` is one of `approved`, `awaiting_approval`, `insecure_override`,
`revoked`, or `expired`.

### `POST /api/v1/trust/services/{id}/approve`

Request body:

```json
{ "approvalMethod": "operator", "reason": "reviewed release signature" }
```

- `approvalMethod` is `operator` or `auto_approved` (defaults to `operator` when the
  body is empty).
- `reason` is optional; when supplied it must be a string without control characters.
- Pending, non-expired, non-revoked certificates transition to `approved` with the
  requested `approvalMethod`.
- Expired certificates return `409 certificate_expired`; revoked publishers return
  `409 publisher_revoked`.
- Records `trust.publisher.approved` or `trust.publisher.auto_approved`.
- Response:

```json
{
  "service": { "...service row..." },
  "approvalMethod": "operator",
  "auditEvent": {
    "id": "trust-...",
    "timestamp": "2026-12-31T00:00:00.000Z",
    "source": "trust-api",
    "action": "trust.publisher.approved",
    "actor": "local-admin-token",
    "subject": "demo",
    "serviceId": "demo",
    "outcome": "success",
    "statusCode": 200,
    "summary": "Publisher certificate approved for demo.",
    "reason": "reviewed release signature",
    "correlationId": "..."
  }
}
```

### `POST /api/v1/trust/publishers/{id}/revoke`

Revokes a publisher certificate. Services pinned to that publisher move to `revoked`
unless that service has `allowInsecureExecution` enabled, in which case it remains
`insecure_override`.

Optional request body: `{ "reason": "compromised key" }`.

Records `trust.publisher.revoked` and returns:

```json
{
  "publisherId": "publisher-a",
  "revoked": true,
  "services": [ { "...service row..." } ],
  "auditEvent": { "...trust.publisher.revoked event..." }
}
```

### `POST /api/v1/trust/services/{id}/insecure`

Sets insecure overrides for one service only:

```json
{
  "allowInsecureExecution": true,
  "allowInsecureUpdates": false,
  "reason": "local development fixture"
}
```

- At least one of `allowInsecureExecution` or `allowInsecureUpdates` must be present.
- Enabling either flag requires a non-empty `reason`.
- The override never propagates to another service, even one sharing the same publisher.
- Records `trust.service.insecure_updated` and returns the updated service row plus the
  audit event.

## Structured audit events

Trust mutations emit metadata-only audit events with:

- `action`: `trust.publisher.approved`, `trust.publisher.auto_approved`,
  `trust.publisher.revoked`, or `trust.service.insecure_updated`;
- `source`: `trust-api`;
- `actor`, `subject`, `serviceId`, `timestamp`, `correlationId`, `summary`, and optional
  `reason`.

These structured events are returned on the mutation response and are also included in
authenticated `GET /api/audit` pages alongside runtime lifecycle audit events.

## Launcher usage

```text
service-lasso start --auto-approve
service-lasso restart --auto-approve
service-lasso serve --auto-approve
```

Without `--auto-approve`, services whose publisher certificate is pending remain
`awaiting_approval` and are refused at start with the 409 response above.
