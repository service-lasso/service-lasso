# SPEC-2066 — Admin read projections

Active development for Core #2066 and TUI #190. Telemetry belongs to Core #1973.

AP-1. Authenticated GET `/api/operator/v2/security`, `/mcp`, `/network`,
`/installed` and `/routes` use the existing v2 envelope, bounded snapshot pages,
actor/runtime/query binding, expiry and strict query validation. Require actual
workspace read authority before reading sources. Preserve existing transport
Host, Origin, OAuth scope, operating-mode and rate-limit enforcement where used.
Unavailable or invalid sources produce `source_unavailable`.

AP-2. Security rows describe actual runtime auth policy booleans, finite actor
kind and effective known permissions, built-in group/permission catalogues and
configured provider kinds. Expand wildcard authority over the real permission
catalogue. No persisted assignment registry is implied. Exclude actor IDs,
claims, provider URLs, network addresses, paths, credentials and secret values.

AP-3. MCP reports actual configured disabled/read-only/guarded status. Capability
rows derive from the existing enabled MCP capability inventory and contain only
kind and bounded inventory name. Disabled transport has a status row. Capability
inventory denotes advertised public support. Per-actor mutation permission is
resolved separately by guarded action availability and confirmed execution.
Enabled MCP snapshots additionally bind effective transport mode, authenticated
actor, client, profile and canonical unique scope set. These fields stay private.

AP-4. Network rows derive from actual service network metadata and lifecycle
allocated ports. Expose bounded service/endpoint labels, finite kind, protocol,
exposure/source, valid port and allocation availability. Valid declarations with
other URL protocols or unnegotiated port zero have nullable protocol/port. Keep
colon-bearing endpoint IDs; otherwise unrepresentable IDs use bounded stable
opaque source ordinals in a service-scoped namespace. Exclude resolved URLs, bind
addresses, portmapping strings and variable values.
Endpoint display IDs and labels share the existing route metadata privacy
predicate. A hidden source identity also hides generated proxy name derivatives.
Opaque endpoint identifiers use `~<ordinal>` scoped by the row's explicit
service ID. Snapshot row IDs use the view, service ordinal and endpoint ordinal,
fit the existing 128-byte ID limit and identify observations. Generated resource
names are bounded display metadata. No identity contains a hash of hidden text.

AP-5. Installed rows expose the current discovered declaration and actual
installed/configured/running state, role, bounded declared version and separate
materialized GitHub release tag when installation actually records one. Keep
uninstalled declarations visible with their real state. Manifest presence cannot
stand in for installed state.

AP-6. Routes derive from existing effective route metadata. Expose bounded
service/endpoint labels, finite provider/configuration source/state/protocol,
port and exposure. Generated Traefik identifiers/TLS/entrypoints describe route
intent. `intentOnly` explicitly identifies generated proxy intent. Do not infer
observed deployment from projected route state. Exclude rules, host/path/bind,
URLs and arbitrary interpolation material.

AP-7. Pure projection tests cover nontrivial positive sources, unsupported and
invalid metadata and marker-based secret/claim exclusion. Actual HTTP tests cover
authentication/permissions, every populated projection, strict queries, paging
and stale bindings. Existing v2 product E2E must exercise real rows. Final source
review, required CI and exact postmerge readback precede completion.

AP-8. The normal v2 test entrypoint assigns owned workspace, instance-registry
and host-port-registry paths before spawning tests. Explicit inputs follow the
existing isolated runner's all-three, absolute, distinct path policy, require
absent registry leaves and an absent/empty workspace, and cannot alias normal
runtime defaults. Preserve existing workspace/registry bytes. Preserve the complete
current v2 file roster, concurrency one, visible TAP, coverage option and actual
Node close exit/signal. Keep full `npm test` and qualification workflow semantics.
New Admin fixtures independently scope their registry paths and restore the
caller environment after their server stops. Prove input boundaries, inherited
output and actual child exit/signal using owned fixtures.

Shared route and plan writes follow terminal delivery. TUI screen acceptance is
tracked by separate screen PRs. This Core change provides their data contracts.
