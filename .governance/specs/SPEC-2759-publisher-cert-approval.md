# Development · #2759 · Publisher certificate approval and per-service insecure execution/update policy

## P1 · Namespace isolation and protected records

Publisher keys and per-service insecure overrides use separate protected trust
namespaces. Publisher references are exactly
`trust/publishers/<publisherId>/<keyId>` and insecure policy references are
exactly `trust/policies/insecure/<serviceId>`. Both namespaces are structurally
isolated from `trust/tls/*`: a reference outside its declared prefix, any
`trust/tls/` access, traversal segment, empty segment, separator, control
character or invalid identifier is rejected before storage or verification.

Every publisher record stores `publisherId`, `displayName`, `keyId`, a 32-byte
Ed25519 public key and its lowercase SHA-256 fingerprint, a `scope` containing
`repositories` and `serviceIds`, inclusive `validFrom` / `expiresAt` bounds,
`status` (`active` | `disabled` | `revoked`), an `approval` record
(`approvedAt`, `approvedBy`, `approvalMethod`: `built_in` |
`fingerprint_confirmed` | `imported_cert`), optional `rotatedFromKeyId`, and a
monotonic `revision`.

Every publisher record and insecure policy record carries an HMAC-SHA256
integrity tag over `(reference + revision + canonical record)`. Domain-separated
HMAC keys are derived from the 32-byte Broker master key with separate labels
for publisher records, insecure policy records and install receipts. HMAC
verification is constant time through `ring::hmac::verify`. Canonical JSON sorts
object keys recursively so declaration order cannot cause false mismatches.
Read-time verification always checks the HMAC, record/reference identity,
fingerprint, and revision against a persisted high-water revision map. Copying
a validly signed record to another reference, editing any field, or rolling a
reference back to an older validly signed revision is rejected.

## P2 · Built-in and third-party publisher approval

The built-in official `service-lasso` publisher key is pinned in the catalog
trust module using the same Ed25519 verification pattern as
`rust/updater/src/lib.rs`, is scoped to repository pattern `service-lasso/*` and
services `*`, and is recorded with `approvalMethod = built_in`.

Third-party publishers require explicit operator approval; there is no
trust-on-first-use or silent trust. Operators approve by supplying the SHA-256
fingerprint that must match the Ed25519 public key, or by importing the public
key as raw 32-byte hexadecimal or a PEM SubjectPublicKeyInfo DER envelope with
Ed25519 OID `1.3.101.112`. Approval records the operator identity and method.
Key rotation accepts either an old-key-signed `KeyRotationStatement` or an
explicit operator-approved rotated key stored in the trust store, and records
`rotatedFromKeyId`.

## P3 · Deny-by-default three-gate enforcement

- **Gate 1 — Download/Install.** Verify the detached Ed25519 signature over the
  canonical release manifest (`serviceId`, `version`, `repository`, `asset`,
  `sha256`, monotonic `sequence`). Require an active, approved publisher within
  its validity window whose repository and service scope match. Manifests must
  agree with the exact catalog selection. Verify the archive SHA-256 before
  extracting or publishing anything into the cache; refused packages never
  populate the cache or leave staging directories.
- **Gate 2 — Update.** First verify the HMAC of the current install receipt.
  Require the same pinned `publisherId` as the install receipt, rejecting a
  publisher swap even when the replacement publisher is also approved for that
  repository and service. Require either the same `keyId` or a valid key
  rotation (signed by the old key or explicitly operator-approved in the trust
  store). Require non-decreasing manifest `sequence`; downgrade is rejected.
  Verify the next manifest, archive SHA-256 and trust before extraction, then
  write an updated HMAC-signed install receipt.
- **Gate 3 — Launch.** Verify the install receipt HMAC, bind it to the exact
  selection and cache identity, and verify cached files and payload digest via
  the catalog receipt inventory. Require the pinned publisher key to remain
  active, within its validity window and in scope. A revoked, disabled or
  expired publisher blocks launch of an already-installed service.

## P4 · Per-service insecure overrides

`allowInsecureExecution` and `allowInsecureUpdates` default to `false`. Each
service has a separate HMAC-protected vault policy record under
`trust/policies/insecure/<serviceId>` storing both flags, `actor`, `timestamp`,
required `reason`, and monotonic `revision`. Policies are never inherited by
dependencies or other services. Turning an insecure flag off restores
deny-by-default enforcement on the next update or launch.

When `allowInsecureExecution` is true, Gate 1 and Gate 3 may accept an unsigned
or untrusted package for that exact service, but archive SHA-256 and cached
payload integrity are still verified. When `allowInsecureUpdates` is true,
Gate 2 may accept an unsigned or untrusted update for that exact service, but
archive SHA-256 is still verified. Persistent warning status is exposed for
Admin, TUI and CLI through the trust store warning projection. Every trust
mutation, denial, insecure toggle, insecure download/install, insecure update
and insecure launch appends a structured audit event; optional JSONL output is
chain-compatible with `rust/audit`.

## P5 · Positive acceptance criteria

1. The built-in pinned official `service-lasso` publisher installs a signed
   in-scope release and writes a verifiable HMAC-signed trusted receipt.
2. A third-party publisher approved by matching SHA-256 fingerprint installs its
   signed release.
3. A third-party publisher imported by PEM Ed25519 public key (or raw 32-byte
   hex) installs its signed release.
4. A same-publisher update with equal or higher sequence succeeds and replaces
   the pinned receipt.
5. An old-key-signed rotation statement updates to the new active key and
   advances the pinned `keyId`.
6. An explicitly operator-approved rotation update succeeds and advances the
   pinned `keyId`.
7. Enabling `allowInsecureExecution` permits unsigned install and launch for
   that exact service, still verifies SHA-256, exposes warning status and emits
   audit events.
8. Enabling `allowInsecureUpdates` permits an unsigned update for that exact
   service, still verifies SHA-256 and emits audit events.
9. Turning insecure flags off immediately restores deny-by-default update and
   launch checks.

## P6 · Negative acceptance criteria

1. An unsigned package is rejected by default on install, and the cache is not
   extracted or populated.
2. An unknown publisher key is rejected.
3. A bad Ed25519 signature or any tampered manifest field is rejected.
4. A repository or service outside publisher scope is rejected.
5. A publisher swap on update is rejected even when the second publisher is
   active and approved for the same repository and service.
6. A sequence downgrade on update is rejected.
7. An expired publisher is rejected on install, update and launch.
8. A disabled publisher is rejected on install, update and launch.
9. A revoked publisher is rejected on install, update and launch, including
   blocking launch of an already-installed service.
10. A tampered trust record fails HMAC verification.
11. A valid trust record copied from another reference fails reference-bound
    HMAC verification.
12. A rolled-back older validly signed trust record fails monotonic
    high-water revision verification.
13. A tampered install receipt or tampered extracted payload file is rejected
    at launch, even while insecure execution is enabled.
14. `trust/tls/*`, traversal and malformed namespace references are rejected by
    the publisher and policy stores.
15. Enabling insecure execution and update flags for service A never allows
    insecure install, update or launch for service B or a dependency of A.

## Tests and evidence

- `rust/catalog/src/trust.rs` unit coverage for canonical serialization, HMAC
  binding, records, rotation, policy and audit.
- `rust/catalog/src/lib.rs` local-transport extraction tests proving archive
  digest verification precedes extraction and refused archives leave no cache
  or staging payload.
- `rust/catalog/tests/publisher_trust.rs` positive and negative gate, trust,
  rotation, tamper, rollback, namespace and non-inheritance coverage.
- Existing `rust/catalog`, `rust/core`, `rust/api` and `rust/launcher` suites
  remain compatible because `Installer::acquire` and
  `Installer::verify_cached` keep their existing behavior and signatures.

## Documentation impact

- `docs/components/service-admin/publisher-trust-and-insecure-policy-guide.md`
- Cross-reference from
  `docs/components/service-admin/security-and-access-operator-guide.md`
