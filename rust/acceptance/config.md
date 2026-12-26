# Dedicated native configuration editor

This opt-in development profile edits a newly prepared catalog. It never edits
its source catalog or adopts an existing destination. A fresh native workspace,
new destination, exact source declarations and administrator identity are explicit
inputs. Start with `lasso-gateway --prepare-editor SOURCE NEW_CATALOG FRESH_WORKSPACE`.
Then launch the gateway normally with `LASSO_WRITABLE_CATALOG=1` and the prepared
catalog. The ordinary gateway remains read-only and refuses this catalog without
the flag. Catalog custody lasts until service handles are released.

Administrator GET `/api/services/:id/config` returns a document, byte hash and
native revision. PUT on that exact route requires JSON `{content, expectedHash,
expectedRevision}` and an `Idempotency-Key` header. Optional actor/reason strings
are ignored for attribution. Only a completely stopped runtime can save. Raw
documents stay inside the supervisor; the policy child sees only editor intent.
Unknown, malformed and sensitive documents, launch/acquisition/Broker authority
changes, stale CAS, foreign ownership, redirected paths and capacity overflow
refuse before publication. Native responses use relative `service.json` paths.

The previous content and pending publication are journaled before private staging
and atomic replacement. Native acceptance precedes the durable receipt. Reopen
completes a matching already-published write, aborts an unpublished write and
refuses divergent files or generations. Replaying the same actor-bound key never
writes again. Backups and receipts are bounded by count and byte quota.

Run `node rust/acceptance/config.mjs ABSOLUTE_BIN_DIR` after the reference and
native binaries are built. It uses disposable reference/native listeners and
compares actual reads, normalized saves and backups; it proves permission/CAS
refusal, one-winner races and replay after restart. `cargo test --locked
--manifest-path rust/core/Cargo.toml --test editor` independently exercises the
actual prepared, privately staged, published, accepted and receipted boundaries,
plus redirection, divergent stages and native-generation ambiguity. Those are
controlled filesystem interruptions, not power-loss or hardware qualification.

This is a strict-CAS, credential-free declaration profile, limited to 32 KiB per
document and bounded journal capacity. The preparer copies declaration documents,
not service data or local executable assets. Existing environment variable names
may be updated, while launch programs, arguments, acquisition pins, dependency
and Broker authority declarations stay immutable. Unsupported/sensitive inputs
are refused instead of redacted into a lossy editable document. The receipt
reports `qualified:false`: unchanged legacy unconditional save clients, general
launch/Broker editing and live adoption remain unqualified under #2248.

Failed startup, assertions or shutdown retain the generated fixture, with its
path reported before teardown. Only a fully successful run with confirmed
natural process closure removes its root; no failure is converted to success
by cleanup.
