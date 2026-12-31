---
title: Vault TLS CA
sidebar_label: Vault TLS CA
---

# Vault TLS CA

Service Lasso includes a built-in local TLS certificate authority (issue
[#2760](https://github.com/service-lasso/service-lasso/issues/2760)) whose root
private key stays sealed inside `@secretsbroker`. Services such as Traefik and
nginx receive short-lived leaf certificates through lease-scoped runtime files
instead of reading persistent mkcert output from a service data directory.

## Architecture

- `@secretsbroker` holds the sealed ECDSA P-256 Root CA. Private key material is
  stored under `trust/tls/localcert/root-ca-key` and never leaves the vault.
- The public root certificate is available at `trust/tls/localcert/root-ca`
  through `GET /v1/trust/tls/root-ca`.
- Leaf certificates are issued on demand (and renewed before expiry) through
  `POST /v1/trust/tls/issue-leaf` with explicit service identity, lease identity,
  and SAN domains.
- A CSPRNG-generated, per-install PKCS#12 passphrase is stored at
  `trust/tls/localcert/pkcs12-password`. It replaces the old fixed mkcert
  `changeit` password. PFX bytes and passphrase are delivered only under a
  scoped lease.
- On launch, `TlsSecretProjector` materializes only `leaf-cert.pem`,
  `leaf-key.pem`, and optionally `leaf.pfx` into a lease-scoped runtime
  directory (`0700` directory, `0600` files on Unix). The root CA key is never
  projected.
- Renewal atomically writes a same-directory temporary file with `0600`
  permissions, calls `sync_all`, and renames it over the target file. Consumers
  therefore reload a complete file and never observe partial writes.
- On stop, projected files and the lease directory are removed idempotently.

## Namespace isolation

`trust/tls/*` and `trust/publishers/*` are separate trust domains:

| Namespace | Purpose |
| --- | --- |
| `trust/tls/*` | Built-in local TLS CA material (`trust/tls/localcert/*`). |
| `trust/publishers/*` | Publisher certificate approval and publisher trust roots (separate workstream). |

The broker TLS guard accepts only non-CA-key `trust/tls/*` references. It
rejects any `root-ca-key` or `*-ca-key` reference, any `trust/publishers/*`
reference, any reference outside `trust/tls/*`, and path traversal or invalid
service/lease identifiers. Do not request, project, or copy
`trust/tls/localcert/root-ca-key` into a service directory.

## Vault store hardening

Broker vault records use AES-256-GCM with AAD bound to the exact secret
reference. Reads remain backward-compatible with legacy records, require a
monotonic revision, and verify an HMAC integrity tag. A record moved to another
reference, a rolled-back revision, or a tampered ciphertext fails closed.

## Wire Traefik to projected TLS files

Point Traefik's dynamic file provider at the projected runtime paths. For
example, a projected lease directory under the Traefik runtime tree yields:

```yaml
tls:
  certificates:
    - certFile: "/path/to/runtime/tls/@traefik/<lease-id>/leaf-cert.pem"
      keyFile: "/path/to/runtime/tls/@traefik/<lease-id>/leaf-key.pem"
```

`render_traefik_tls_config` produces this shape from `ProjectedTlsFiles`.
Enable Traefik file-provider watching (`providers.file.watch: true`) so Traefik
detects the atomic rename and reloads the renewed certificate. Because the
write-temp + rename happens in the same directory, the watcher sees a complete
file replacement rather than a half-written certificate.

For nginx or other TLS consumers, configure the same projected `leaf-cert.pem`
and `leaf-key.pem` paths (or deliver the scoped PFX and passphrase through the
lease) and reload on file change.

## PKCS#12 and passphrase delivery

When a service needs PKCS#12 (for example Java clients), request PFX issuance in
the scoped lease. The broker returns `leaf.pfx` bytes together with the
per-install passphrase from `trust/tls/localcert/pkcs12-password`. The passphrase
is not `changeit`, is not stored beside `mkcert.pfx`, and is never written to
logs or status output. The projector writes `leaf.pfx` only when PFX delivery is
requested and removes stale PFX material when it is not.

## Migrate away from `@localcert/data/` mkcert files

Legacy `@localcert` setup generated `rootCA-key.pem`, `mkcert.pfx` (with
`changeit`), `mkcert.key`, and `mkcert.pem` under the plain service data
directory. Treat those files as exposed and migrate as follows:

1. Stop consumers that read the old `@localcert/data/` files.
2. Provision/confirm the Vault TLS CA in `@secretsbroker` and verify
   `GET /v1/trust/tls/root-ca` returns the public root certificate.
3. Update Traefik/nginx/service manifests to consume the projected runtime files
   or scoped PFX lease instead of `mkcert.pem` / `mkcert.key` / `mkcert.pfx`.
4. Start services and verify they serve a leaf certificate whose SANs match the
   requested local names.
5. Remove the old `rootCA-key.pem`, `mkcert.pfx`, `mkcert.key`, and `mkcert.pem`
   files from the service data directory after confirming nothing references
   them.

Existing localcert setup steps remain available for compatibility, but new
deployments must not rely on plain `rootCA-key.pem` or the fixed `changeit`
passphrase.

## Trust the public CA on the host or browser

Use the Core helper to operate only on the public `rootCA.pem`:

```text
lasso trust ca status   --data-dir <data-dir>
lasso trust ca install  --data-dir <data-dir>
lasso trust ca uninstall --data-dir <data-dir>
```

The helper:

- reads only `<data-dir>/rootCA.pem` and refuses `rootCA-key.pem` or any other
  path;
- accepts only public X.509 `CERTIFICATE` PEM blocks, computes the DER SHA-256
  fingerprint, and rejects empty/invalid PEM, non-certificate content, or any
  PEM containing a `PRIVATE KEY` block (even alongside a certificate);
- provides install/uninstall/status/plan hooks for Linux `ca-certificates`,
  macOS Keychain, Windows Certificate Store, and NSS trust databases.

Operator actions that modify system trust stores require explicit invocation and
appropriate elevation. `status` and planning do not mutate host trust.
