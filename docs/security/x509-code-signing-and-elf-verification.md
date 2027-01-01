---
title: X.509 code signing and Linux ELF verification
slug: /security/x509-code-signing-and-elf-verification
---

# X.509 code signing and Linux ELF verification

Service Lasso verifies publisher certificate chains and every Linux ELF executable in a
service payload before install, update, and launch. This complements the approval and
certificate expiry API described in
[Trust approval and certificate expiry API](trust-approval-and-expiry-api.md).

No private key material, filesystem path, or raw certificate body is returned by the
trust APIs.

## X.509 code-signing certificates

Publisher records under `trust/publishers/<publisherId>/<keyId>` support two certificate
kinds:

- `ed25519` (existing default, backward compatible)
- `x509_code_signing`

X.509 records parse leaf, optional intermediate, and optional root CA certificates from
PEM or DER. The following properties are enforced:

- The leaf certificate must be X.509 v3 and include the code-signing Extended Key Usage
  OID `1.3.6.1.5.5.7.3.3`. A certificate carrying only `serverAuth`
  (`1.3.6.1.5.5.7.3.1`) or missing `codeSigning` is rejected.
- Leaf and issuer certificates must be within their `NotBefore` / `NotAfter` windows.
- Every CA certificate must have `BasicConstraints.cA == true` and, when Key Usage is
  present, `keyCertSign`.
- Every certificate signature is verified cryptographically from leaf to trusted root.
  Supported algorithms are Ed25519, ECDSA P-256 SHA-256, ECDSA P-384 SHA-384, and RSA
  PKCS#1 v1.5 SHA-256/384/512.
- Release and ELF manifest signatures are verified using the approved leaf certificate's
  public key.

Each record pins the lowercase SHA-256 certificate fingerprint and SHA-256 SPKI
fingerprint. Records remain protected by the existing reference-bound HMAC and monotonic
revision checks.

### Certificate continuity on update

An install receipt pins the signing certificate fingerprint. An update signed by a
different certificate is rejected unless the publisher record explicitly links rotation
with `rotated_from_fingerprint` (and `rotated_from_key_id` when the key identifier also
changes) or uses the existing explicitly approved key-rotation flow. A different approved
certificate alone is not sufficient to replace the pinned certificate.

### Import and approval

```rust
store.import_publisher_certificate(
    "acme",
    "Acme Publisher",
    "acme-x509-v1",
    certificate_bundle_pem,
    scope,
    valid_from,
    expires_at,
    "operator",
    now_unix,
)?;

store.approve_x509_by_fingerprint(
    "acme",
    "Acme Publisher",
    "acme-x509-v1",
    certificate_bundle_pem,
    &certificate_sha256_fingerprint,
    scope,
    valid_from,
    expires_at,
    "operator",
    now_unix,
)?;
```

`import_publisher_key` also accepts a PEM certificate bundle for convenience. Explicit
certificate rotation uses `rotate_publisher_certificate`, which records the previous
certificate fingerprint and key identifier.

## Per-binary Linux ELF verification

Release manifests include an optional `elf_binaries` map from normalized relative POSIX
paths to lowercase SHA-256 digests:

```json
{
  "serviceId": "demo",
  "version": "1.2.3",
  "repository": "acme/demo",
  "asset": "demo.zip",
  "sha256": "<archive-sha256>",
  "sequence": 7,
  "elf_binaries": {
    "bin/demo": "<sha256-of-bin/demo>",
    "libexec/helper": "<sha256-of-libexec/helper>"
  }
}
```

The `elf_binaries` map is part of the canonical signed manifest payload and is persisted
in the HMAC-sealed install receipt. Existing manifests with no ELF map serialize without
the field and remain valid when their payload contains no ELF binaries.

During install, update, and launch Service Lasso recursively scans the extracted payload
for files beginning with the 4-byte ELF magic `\x7fELF`. Symlinks are rejected and paths
are normalized with `/`. Verification fails closed when:

- an ELF binary in the payload is not listed in the signed manifest;
- a detected ELF binary's computed SHA-256 differs from the signed digest;
- a listed ELF binary is missing or changed;
- the manifest is missing, unsigned, or has an invalid signature;
- the signer certificate/key is unapproved, disabled, revoked, expired, out of scope, or
  the X.509 leaf lacks the code-signing EKU.

Refused packages are not left in the payload cache.

### Insecure override

Per-service insecure overrides can bypass ELF verification for that single service only:

- `allowInsecureUpdates` allows an install/update with an invalid or missing ELF manifest.
- `allowInsecureExecution` allows launch of a payload whose ELF manifest was bypassed.

Every bypass emits a chained `trust.elf.insecure` audit event recording the gate, service,
and inventory metadata. Denials emit `trust.<gate>.denied`. Overrides never propagate to
another service or dependency.

## Trust API metadata

`GET /api/v1/trust/certificates` and `GET /api/v1/trust/services` keep all existing
Ed25519 and TLS fields unchanged. For X.509 code-signing certificates they additionally
surface:

- `certKind`: `x509_code_signing` (or `ed25519` where explicitly declared)
- `subject`, `issuer`, `serial`
- `eku`: array of EKU OIDs and/or names
- `fingerprint`: SHA-256 certificate fingerprint
- `spkiFingerprint`: SHA-256 SubjectPublicKeyInfo fingerprint
- `expiresAt`, `daysUntilExpiry`, `expiryStatus` (`valid` | `expiring_soon` | `expired`)
