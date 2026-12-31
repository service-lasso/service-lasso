# SPEC-2760: Vault TLS CA

Issue: #2760. Branch: `feature/2760-vault-tls-ca`.
Status: Development (implementation and focused native tests).

## Intent

Provide a built-in local TLS certificate authority whose private root key never
leaves the `@secretsbroker` vault, and deliver short-lived SAN leaf material to
Traefik, nginx, and other local services through lease-scoped, owner-only
runtime files. Previously `@localcert` materialized mkcert output (including
`rootCA-key.pem` and a fixed `changeit` PKCS#12 password) in plain service data
directories. This spec replaces that exposure with vault-sealed CA custody,
on-demand leaf issuance, hardened vault storage, ephemeral projection, and a
public-only host trust-store helper.

This work is strictly isolated from the parallel #2759 Publisher Certificate
Approval workstream (`SPEC-2759`, `rust/catalog`, `rust/updater` publisher-trust
files, and `trust/publishers/*`).

## Scope

### In scope

- **VTLS-1 — Namespace isolation.** The built-in Vault TLS CA lives exclusively
  under `trust/tls/*`, with localcert material under `trust/tls/localcert/*`.
  It is strictly isolated from `trust/publishers/*`. A strict ref guard accepts
  only non-CA-key `trust/tls/*` refs and rejects root CA key refs
  (`root-ca-key`, `*-ca-key`), cross-namespace `trust/publishers/*` refs, any
  non-`trust/tls/*` ref, path traversal, invalid characters, and empty/oversize
  values.
- **VTLS-2 — Sealed root CA custody.** `@secretsbroker` owns an ECDSA P-256 Root
  CA. Private key material is sealed inside the broker vault at
  `trust/tls/localcert/root-ca-key` and never leaves the vault: no API response,
  projected runtime file, log, receipt, or host trust store receives it. Only
  the public root certificate is readable at `trust/tls/localcert/root-ca`.
- **VTLS-3 — On-demand leaf issuance and renewal.** Broker exposes
  `GET /v1/trust/tls/root-ca` for the public root CA and
  `POST /v1/trust/tls/issue-leaf` for SAN leaf issuance/renewal. Leaf requests
  are scoped by `service_id` plus explicit `domains`, `ips`, `validity_days`,
  `include_pkcs12`, and `include_client_auth`. The wire contract matches the Go
  sibling implementation with snake_case payload fields.
- **VTLS-4 — Random per-install PKCS#12 passphrase.** The PKCS#12 passphrase is
  generated with a CSPRNG per installation and stored in the vault at
  `trust/tls/localcert/pkcs12-password`. The legacy fixed `changeit` password is
  removed from the supported path. PFX material and its passphrase are delivered
  only through a scoped lease.
- **VTLS-5 — Vault store hardening.** `lasso-secretsbroker` encrypts stored
  values with AES-256-GCM using AAD bound to the exact ref. Reads remain
  backward-compatible with legacy records, enforce a monotonic revision, and
  verify an HMAC integrity tag. Tampering, ref swapping, rollback, and
  cross-ref substitution fail closed.
- **VTLS-6 — Scoped ephemeral projection.** `TlsSecretProjector` materializes
  only `leaf-cert.pem`, `leaf-key.pem`, and optionally `leaf.pfx` into a
  lease-scoped runtime directory. On Unix the lease directory is mode `0700` and
  files are owner-only mode `0600`. Renewal uses atomic write-temp + `sync_all`
  + rename in the same directory so Traefik/nginx never observe partial files.
  Stop cleanup removes projected files and the lease directory idempotently.
  A helper renders Traefik dynamic file-provider YAML pointing `certFile` and
  `keyFile` at the projected paths.
- **VTLS-7 — Public-only OS/browser trust helper.** Core exposes a trust-store
  helper (`lasso trust ca install|uninstall|status`) with `TrustCaAction`
  (`Install`, `Uninstall`, `Status`), strict public certificate validation, and
  install/uninstall/status/plan hooks for Linux `ca-certificates`, macOS
  Keychain, Windows Certificate Store, and NSS. It operates strictly on the
  public `rootCA.pem`, validates only public X.509 `CERTIFICATE` PEM blocks,
  computes SHA-256 fingerprints, and hard-rejects private key blocks or
  non-certificate content.

### Out of scope

- Publisher certificate approval, publisher trust roots, and `trust/publishers/*`
  behavior (owned by #2759).
- Vendor-specific ACME/CA servers, hardware security modules, FIPS claims, or
  remote CA operation.
- Automatic host trust installation without explicit operator invocation.
- Changes to `rust/catalog`, `rust/updater`, or publisher-trust files.
- Live release qualification or GA promotion.

## Acceptance Criteria

- **AC-2760-1:** The broker ref guard accepts `trust/tls/localcert/leaf-cert`
  and rejects `trust/tls/localcert/root-ca-key`, any `*-ca-key` ref,
  `trust/publishers/official/key-1`, non-`trust/tls/*` refs, `..` traversal,
  backslashes, control characters, and invalid service/lease identifiers.
- **AC-2760-2:** Broker HTTP client performs fixed-route GET
  `/v1/trust/tls/root-ca` and POST `/v1/trust/tls/issue-leaf` exchanges using
  the existing local transport/deadline/response bounds. It parses snake_case
  `root_ca_pem`, `leaf_cert_pem`, `leaf_key_pem`, optional `pkcs12_base64`, and
  optional `pkcs12_password_ref`, correlates `serviceId` only when present (and
  requires `@secretsbroker`), validates `pkcs12_password_ref` with the TLS ref
  guard, requires PKCS#12 bytes plus a valid password reference/passphrase when
  `include_pkcs12` is true, and rejects malformed, invalid-ref, or
  private-key-less payloads.
- **AC-2760-3:** Projection creates a `0700` lease directory containing only
  `leaf-cert.pem` and `leaf-key.pem` (plus `leaf.pfx` only when requested and
  supplied with a passphrase), with `0600` file modes on Unix.
- **AC-2760-4:** Refresh atomically replaces projected files via same-directory
  temp files with `0600` permissions, `sync_all`, and rename, preserving modes
  and leaving no temp files; cleanup removes all projected files and the lease
  directory and is idempotent.
- **AC-2760-5:** Traefik YAML generation emits `tls.certificates` with exact
  `certFile`/`keyFile` projected paths suitable for file-provider reload on
  atomic rename.
- **AC-2760-6:** `validate_public_ca_pem` accepts public X.509 `CERTIFICATE` PEM
  and computes its DER SHA-256 fingerprint; it hard-rejects empty/invalid PEM,
  non-certificate PEM blocks, extra non-whitespace content, and any PEM
  containing a `PRIVATE KEY` block even alongside a certificate.
- **AC-2760-7:** Trust helper plans/status/install/uninstall hooks for Linux
  `ca-certificates`, macOS Keychain, Windows Cert Store, and NSS, and refuses to
  operate on any path other than public `rootCA.pem` (including
  `rootCA-key.pem`).
- **AC-2760-8:** New and existing broker and core crate tests pass.

## Tests and Evidence

### Positive test matrix

| Area | Evidence |
| --- | --- |
| Broker projection | Unix mode assertions: lease dir `0o700`, `leaf-cert.pem`/`leaf-key.pem` `0o600`; content matches supplied material; optional `leaf.pfx` present only when requested. |
| Broker atomic refresh | Renewal changes file contents; modes remain `0o600`; directory contains no temp files; optional PFX refresh works. |
| Broker cleanup | Stop cleanup removes files and lease directory; repeated cleanup succeeds. |
| Broker Traefik helper | Rendered YAML includes `tls.certificates` and exact quoted `certFile`/`keyFile` paths. |
| Broker HTTP client | Local mock server round-trip for `GET /v1/trust/tls/root-ca` and `POST /v1/trust/tls/issue-leaf` using exact snake_case Go-contract payloads, including `pkcs12_base64` and `pkcs12_password_ref` handling. |
| Core public CA validation | Valid public certificate PEM accepted; deterministic SHA-256 DER fingerprint computed. |
| Core trust helper | Plan/status/install/uninstall hooks for Linux, macOS, Windows, and NSS; fake executor captures hooks without changing host trust. |
| Core localcert bridge | `localcert.rs` references the public `rootCA.pem` validation helper. |

### Negative test matrix

| Area | Evidence |
| --- | --- |
| Broker ref guard | Rejects `trust/tls/localcert/root-ca-key`, `vendor-ca-key`, `trust/publishers/official/key-1`, `services/...`, `trust/tls/../publishers/x`, backslashes, and malformed refs. |
| Broker scope guard | Rejects path traversal/invalid `service_id` and `lease_id` (for example `../x`, `a/b`, `.`, `..`, empty, control characters) before creating directories. |
| Broker payload guard | Rejects empty leaf cert/key, private-key-less key payload, invalid or cross-namespace `pkcs12_password_ref`, and PFX request without PKCS#12 bytes plus password reference/passphrase. |
| Core PEM guard | Rejects PEM containing `PRIVATE KEY` even alongside a `CERTIFICATE`; rejects empty PEM, malformed base64, non-certificate markers, trailing junk, and non-`rootCA.pem` paths. |

## Documentation Impact

- Add operator guide `docs/security/vault-tls-ca.md` covering architecture,
  namespace isolation, Traefik file-provider wiring and atomic reload, PKCS#12
  passphrase delivery, migration from plain `@localcert/data/` mkcert files, and
  `lasso trust ca install|uninstall|status`.
- Link the guide from `docs/security/README.md` and the Docusaurus security
  sidebar category in `docs/sidebars.js`.
- Add broker module docs comments for fixed TLS routes and projection bounds.

## Verification

- Run `cargo test --locked --manifest-path rust/broker/Cargo.toml`.
- Run `cargo test --locked --manifest-path rust/core/Cargo.toml`.
- Confirm no files outside the Vault TLS CA scope were modified, specifically no
  `rust/catalog`, `rust/updater`, `SPEC-2759`, or `trust/publishers/*` changes.
- Review the rendered Traefik YAML helper and Unix permission assertions in the
  broker test output.

## Change Notes

- The broker crate already uses `hyper` for bounded loopback/OS-IPC HTTP with a
  single total deadline and no ambient credential lookup. Vault TLS routes reuse
  that transport rather than adding a second HTTP client stack.
- Root CA generation/sealing, AES-256-GCM store hardening, and the concrete
  `@secretsbroker` route handlers are broker-owned contracts; this repository
  delivers the Core-side broker client, ref/scope guards, projection and
  Traefik helper, public-only trust helper, spec, docs, and focused tests.
- SHA-256 fingerprints for public certificates are computed over DER bytes,
  matching conventional X.509 fingerprints.
- Host trust hooks are represented as explicit command plans executed only
  through an operator-supplied or system executor hook; tests use capturing
  executors and never mutate host trust stores.
- The broker TLS HTTP client aligns with sibling implementation #252: GET
  `/v1/trust/tls/root-ca` returns top-level `root_ca_pem`, and POST
  `/v1/trust/tls/issue-leaf` accepts and returns snake_case fields including
  optional `pkcs12_base64` and `pkcs12_password_ref`. Legacy camelCase response
  field names are not accepted.
