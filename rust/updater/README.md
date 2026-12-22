# Signed native API updates

SPEC-2202 R6, development only. No release key or public feed is provisioned.
The caller must select a private installation root separate from service
data, supply a trusted channel and Ed25519 public keys out of band, and
provide a supervisor that can revoke and validate the policy process.
The service catalog cannot supply any of this authority.

The signed bytes are exactly the UTF-8 payload in the envelope. The payload
binds product, repository, source commit, host, release version, channel,
monotonic sequence, issue and expiry times, schema, protocol, release URL,
size and SHA-256. Reject duplicates and unknown fields. The signed source
commit is a signer assertion. It does not independently attest to a build.
The root remains private to a trusted local identity throughout staging and
process creation. Revocation is checked against caller-supplied local trust.

Select the first signed baseline manually. With default policy an offer only
produces a notification. Automatic activation is opt-in. Pausing, pins,
package-manager ownership and UTC maintenance windows constrain activation.
No service workspace backup is used by this updater. Recovery keeps the
accepted binary offline, fences interrupted trials and quarantines failed
content. Failed restoration leaves the trial pending. The accepted pointer
only advances after supervisor validation. A revoked prior key or changed
prior executable blocks recovery.

Run the isolated native tests with ephemeral keys and disposable binaries.

```sh
cargo test --locked --manifest-path rust/updater/Cargo.toml
```

The interruption tests terminate a process without unwinding during drain,
switch and validation. They do not simulate storage hardware losing writes.
Hosted native execution, the API integration and end-to-end adoption have
separate evidence requirements. No publication or default selection occurs.

For two minutes after automatic activation the supervisor can report distinct
unexpected exits. On the third exit the updater journals recovery to the
previous verified binary if current automatic policy permits that version.
An explicit pause, ownership change, pin or closed window prevents this
automatic switch. The counter survives reopening. The recovery path retains
the channel sequence floor and quarantines the unstable content.

## Retained versions

Before staging a newer offer, the updater checks its private ownership
journal. It protects active, previous and trial executables. It removes a
retired file only when the recorded path and digest still match. Untracked
files and changed or redirected entries stay in place. Locked entries are
retried on later staging attempts. At eight recorded versions the updater
refuses further staging if it cannot free space safely. This bounds managed
versions, not the size of unrelated files in the installation directory.

The updater records its private incoming name before writing any download
bytes. A subsequent open can reconcile interrupted staging without guessing
which temporary files belong to the updater.
