# Publisher trust and insecure policy guide

Publisher trust decides which release publishers may install, update, or launch
catalog services. The default is deny-by-default: an unsigned or untrusted
package is refused before extraction. Per-service insecure flags are explicit,
narrow exceptions for one service and are never inherited by dependencies or
other services.

Use this guide with
[Security and Access](security-and-access-operator-guide.md) and
[Operations Audit](operations-audit-operator-guide.md).

## Built-in official publisher versus third-party publishers

The official `service-lasso` publisher key is built in, pinned by the product,
scoped to `service-lasso/*` repositories, and recorded with approval method
`built_in`. No operator onboarding is required for official service-lasso
releases.

Third-party publishers are never trusted automatically. There is no
trust-on-first-use or silent approval. An operator must explicitly approve a
publisher either by:

- **Fingerprint confirmation:** supply the 32-byte Ed25519 public key and its
  SHA-256 fingerprint; the store rejects the approval unless the fingerprint
  matches the key.
- **Certificate/key import:** import a raw 32-byte hexadecimal Ed25519 key or a
  PEM `PUBLIC KEY` SubjectPublicKeyInfo DER envelope with Ed25519 OID
  `1.3.101.112`.

Each trust record stores publisher id, display name, key id, public key,
fingerprint, repository and service scope, validity window, status (`active`,
`disabled`, `revoked`), approval metadata, optional rotated-from key id, and a
monotonic revision. Records are protected by a Broker-master-key derivative
HMAC bound to the record reference and revision, so tampering, swapping a record
to another reference, or rolling back to an older signed revision is rejected.

## Operator workflows

### CLI

```sh
lasso trust publishers list
lasso trust publishers show acme/acme-1
lasso trust publishers approve acme --key-id acme-1 --key <public-key> \
  --fingerprint <sha256> --repo "acme/*" --service "widget" \
  --valid-from <unix> --expires-at <unix>
lasso trust publishers import acme --key-id acme-2 \
  --cert ./acme-ed25519-pub.pem --repo "acme/*" --service "widget" \
  --valid-from <unix> --expires-at <unix>
lasso trust publishers rotate acme --from acme-1 --to acme-2 \
  --rotation-statement ./rotation.json
lasso trust publishers revoke acme/acme-1 --reason "key compromised"
lasso trust publishers disable acme/acme-1 --reason "maintenance"
```

Key identifiers in the CLI are shown as `<publisherId>/<keyId>`; the protected
store reference is `trust/publishers/<publisherId>/<keyId>`. The store rejects
references outside that namespace, including `trust/tls/*`, traversal segments,
empty segments, and malformed identifiers.

### Admin

The Service Admin trust view is an operator readback for built-in and approved
third-party publishers, approval method, fingerprint, scope, validity window,
status, revision, and persistent insecure warning badges. Mutating approval,
import, rotation, revoke and insecure policy changes require an explicit
operator action and audit reason. If trust state cannot be read or a required
approval signal is missing, stop the mutation and restore connectivity rather
than assuming trust.

### TUI

The TUI exposes the same readbacks and confirmations: publisher status and
scope, key fingerprint, rotation state, and a persistent warning badge on any
service with insecure execution or insecure updates enabled. Warning badges
remain visible while the flag is enabled and clear only after the flag is turned
off. TUI changes require the same explicit confirmation and reason as Admin.

### Read-only MCP

MCP tools may list publishers, show publisher records, and read per-service
insecure warning status. MCP consumer tools are read-only: they must not approve,
import, rotate, revoke, or toggle insecure policy. Any mutation request through
MCP is refused with the operator's required CLI/Admin/TUI action path.

## Using insecure execution and update toggles

Both flags default to `false` and are stored as HMAC-protected per-service vault
policy records under `trust/policies/insecure/<serviceId>` with actor,
timestamp, reason, and monotonic revision.

```sh
lasso service insecure widget --execution on --reason "unsigned internal build"
lasso service insecure widget --updates on --reason "temporary unsigned updates"
lasso service insecure widget --execution off --updates off --reason "restored"
```

- `--execution` / `allowInsecureExecution` allows unsigned or untrusted install
  and launch for that exact service only.
- `--updates` / `allowInsecureUpdates` allows unsigned or untrusted updates for
  that exact service only.
- Archive SHA-256 verification and cached payload integrity checks still run.
  Insecure mode never skips digest verification.
- Enabling a flag on service A does not allow insecure install, update, or
  launch for service B or any dependency of A.
- Turning the flag back off immediately restores deny-by-default checks on the
  next update and launch.

## Handling rotation, publisher mismatch, and revocation

### Key rotation

A key rotation replaces the pinned key while keeping the same publisher id.
Rotation is valid only when the rotation statement is signed by the old key or
when the operator explicitly approved the rotated key in the trust store. The
new key must be active, in-scope, and within its validity window, and the
update manifest's `sequence` must not decrease. The updated trusted receipt
advances to the new `keyId`.

### Publisher mismatch on update

An update manifest naming a different `publisherId` than the install receipt is
refused as a publisher swap, even when the second publisher is also approved for
the same repository and service. If the key id changed under the same publisher
without a valid rotation, refuse the update and review the rotation evidence.

### Disable, revoke, and expiration

- **Disabled** blocks install, update, and launch until re-enabled.
- **Revoked** blocks install, update, and launch permanently for that key,
  including launch of an already-installed service.
- **Expired** (or not yet valid) blocks install, update, and launch.

For an already-installed service, revocation still blocks launch. The only
exception is an explicit per-service `allowInsecureExecution` policy for that
exact service, which still requires an intact cached payload digest.

## Audit events

Every trust mutation, denial, insecure toggle, insecure install/download,
insecure update, and insecure launch emits a structured trust audit event.
Events include actor, action, outcome, reason, service id, publisher/key
metadata, and chain fields compatible with the protected audit JSONL reader.
Inspect **Operations → Audit** for trust approvals, rotations, revocations,
gate denials, insecure policy toggles, and insecure execution/update/launch
events. Audit rows are metadata-only and must never contain private keys,
credentials, or raw payloads.

---

[Component guides](../README.md) · Related:
[Security and Access](security-and-access-operator-guide.md) ·
[Operations Audit](operations-audit-operator-guide.md)
