# Development · #2767 · X.509 code-signing chain verification and per-binary Linux ELF digest verification

## P1 · X.509 code-signing certificate model and chain verification

`lasso-catalog` parses bounded PEM and DER X.509 v3 certificates (leaf plus optional
intermediate and root CA) in `rust/catalog/src/x509.rs`. Parsing extracts the subject DN,
issuer DN, lowercase hex serial number, `NotBefore` / `NotAfter` Unix timestamps,
SubjectPublicKeyInfo (raw DER, algorithm, public key bytes), Extended Key Usage OIDs,
Basic Constraints `cA`, and Key Usage bits. SHA-256 certificate and SPKI fingerprints are
computed as lowercase hex.

The leaf certificate must carry the code-signing EKU OID `1.3.6.1.5.5.7.3.3`. A leaf
carrying only `serverAuth` (`1.3.6.1.5.5.7.3.1`) or missing `codeSigning` is rejected.
Leaf, intermediate, and root validity windows must contain `now`; expired and
not-yet-valid certificates are rejected.

Chain verification requires every issuer to have `BasicConstraints.cA == true` (and
`keyCertSign` when Key Usage is present), verifies each certificate signature over its
TBS DER, and terminates at a trusted root CA. Supported signature algorithms are Ed25519,
ECDSA P-256 SHA-256, ECDSA P-384 SHA-384, and RSA PKCS#1 v1.5 SHA-256/384/512 through
`ring::signature`. Detached release and ELF manifest signatures are verified with the
approved leaf certificate's public key.

Vault-approved publisher records under `trust/publishers/<publisherId>/<keyId>` now carry
`cert_kind` (`x509_code_signing` | `ed25519`) with `serde(default)` for backward
compatibility with existing Ed25519 records. X.509 records store the leaf certificate,
chain certificates, subject/issuer/serial/EKU, certificate fingerprint, and SPKI
fingerprint, all protected by the existing reference-bound HMAC and revision high-water
checks. Existing Ed25519 records serialize and verify unchanged.

## P2 · Certificate continuity across updates

An install receipt pins the signing certificate fingerprint and SPKI fingerprint. On
update, a release signed by a different certificate fingerprint fails closed unless the
new publisher record explicitly links rotation via `rotated_from_fingerprint` (and
`rotated_from_key_id` where the key identifier changes), or the update uses an explicitly
approved rotation path. Same-publisher updates without an explicit rotation link are
rejected even when both certificates are independently approved.

## P3 · Per-binary Linux ELF digest verification

`ReleaseManifest` supports an optional `elf_binaries` map from relative POSIX paths to
lowercase SHA-256 digests. The map is part of the signed manifest payload (omitted when
empty to preserve existing signatures and JSON compatibility) and is copied into the
HMAC-sealed install receipt.

Payload scanning recursively discovers every file beginning with the 4-byte ELF magic
`\x7fELF`, rejects symlinks and traversal, normalizes paths with `/`, and computes each
file's SHA-256. Verification fails closed when:

- a detected ELF binary is unlisted in the signed manifest;
- a detected ELF binary's SHA-256 differs from the signed digest;
- a listed ELF binary is missing or no longer matches its signed digest;
- the manifest is missing, unsigned, or its signature is invalid;
- the signer key/certificate is unapproved, revoked, expired, out of scope, or lacks the
  `codeSigning` EKU.

Install/update verification happens before the trusted receipt is sealed and persisted;
refused packages have their cache payload removed. Launch verification re-checks the
cached payload against the sealed receipt before allowing execution.

## P4 · Explicit insecure overrides and audit events

ELF verification may be bypassed only when the service explicitly enables
`allowInsecureExecution` (execution/launch) or `allowInsecureUpdates` (install/update)
in its HMAC-protected per-service insecure policy. Every bypass appends a chained
`trust.elf.insecure` audit event with gate and inventory metadata; denials append
`trust.<gate>.denied`.

## P5 · API metadata

`GET /api/v1/trust/certificates` and `GET /api/v1/trust/services` remain backward
compatible for existing Ed25519 and TLS rows. X.509 code-signing certificates surface
`certKind`, `subject`, `issuer`, `serial`, `eku`, `fingerprint`, `spkiFingerprint`,
`expiresAt`, `daysUntilExpiry`, and `expiryStatus` without exposing private keys or raw
certificate bodies.

## Acceptance Criteria

1. A valid root CA -> intermediate CA -> leaf code-signing chain signs a release and ELF
   manifest and installs/launches successfully.
2. `serverAuth`-only, expired, not-yet-valid, and untrusted/broken chains are rejected.
3. An unexpected certificate fingerprint change on update is rejected unless explicitly
   rotated.
4. Valid Ed25519-signed and X.509-signed ELF payloads verify; tampered, unlisted, missing,
   and unsigned ELF inventories fail closed.
5. Explicit insecure overrides allow the scoped bypass and record tamper-evident audit
   events.
6. Trust API endpoints surface X.509 metadata while preserving existing Ed25519/TLS row
   compatibility.
7. `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, and `cargo test` pass
   for `lasso-catalog` and `lasso-api`.

## Tests and Evidence

- `rust/catalog/src/x509.rs` unit tests for bounded DER/OID/time parsing.
- `rust/catalog/tests/x509_elf_trust.rs` positive and negative chain, continuity, ECDSA,
  Ed25519/X.509 ELF manifest, tamper, unlisted, unsigned, and insecure-override tests.
- `rust/api/tests/trust_approval.rs` X.509 metadata endpoint coverage.
- `docs/security/x509-code-signing-and-elf-verification.md`.
