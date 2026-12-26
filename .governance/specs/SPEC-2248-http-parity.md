# SPEC-2248 · HTTP dispatch qualification

Active · Development · #2248 / bounded child #2263 · SPEC-2202 R5/R7

## H1 · Disposable behavioral evidence

`node rust/acceptance/http.mjs ABSOLUTE_BIN_DIR` launches only generated
workspaces and synthetic credentials, exercises the native HTTP listener with
Node absent from its PATH, and emits a JSON receipt. No live endpoint is an
input. Receipt failures must omit response bodies and credentials. Confirm
natural gateway shutdown before deleting its workspace; retain unconfirmed
custody for investigation.

## H2 · Static and dynamic dispatch

Dashboard collection, summary and service detail requests retain reference
query-string semantics: query parameters do not become part of a service ID.
Decode a dynamic service ID exactly once, including mixed-case percent escapes
and UTF-8. Reject malformed encodings and decoded path separators/control bytes.
Unknown services remain 404. Exercise authenticated reads and denied mutations.

## H3 · Honest completeness

The HTTP receipt separately records focused checks and outstanding reference
journeys: reference authentication/permissions, public runtime discovery/security,
configuration, service updates,
diagnostics, trusted ingress, subscription streams and reconnect/resumption.
Focused success cannot qualify #2248 or the migration while these journeys lack
positive and negative reference-versus-native observations. Full invocation exits
nonzero on gaps; `--focused` is explicitly scoped verification only. Inventory
comparison retains the committed reference descriptor digest, without claiming
that literal discovery proves endpoint behavior.
