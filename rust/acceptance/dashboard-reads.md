# Focused dashboard observability

After #2263's shared HTTP fixtures land, build the native binaries and reference,
then run `node rust/acceptance/dashboard-reads.mjs ABSOLUTE_BIN_DIR`.

Two real generated listeners compare declared network endpoint order, port
aliases, static URLs, health metadata and empty endpoints. No fixture service is
started and no metadata URL is contacted. Unknown environment selectors, unsafe
URLs or unsupported endpoint kinds refuse the network source before policy IPC.
Free labels, identifiers, targets and port names reject path/control material;
bind addresses and protocol/transport/exposure metadata use closed validation.
Only fixed public port selectors, endpoint bind/port and derived safe URL selectors, and SERVICE_ID are resolved; general variable
and secret resolution remains outside this profile.
Raw and intermediate selector output is capped at 4 KiB, collections at 512
entries and the closed public selector map at 2,048 entries before traversal.
Substitution scans only selectors actually present and never recursively expands
a replacement. Explicit non-string bind/label fields refuse the source.

The checked-in catalog measured at bb490408 has 17 services and 49 declared endpoints; its
reference network JSON is 9,566 bytes, below the 32 KiB projection cap. Oversized
projections return 503 with `source.reason=projection_too_large` and the cap;
they do not terminate the supervisor. A synthetic 218-endpoint negative case
proves that classification separately from the real catalog measurement.
The real checked-in catalog network response is also compared end to end,
including Caddy, Traefik and OpenObserve public endpoint selectors.

The runtime-instance response explicitly scopes its collection to the current
verified supervisor. Its session identifier changes after gateway restart. PID,
API endpoint, version and observed start time are real; global registry state,
reference generation identity, paths and expiring lease metadata are unavailable.
The collection's zero stale/unknown counts describe only that verified current
owner, never other workspaces or a global instance registry.

The bounded #2355 baseline has no metrics/Inbox producer binding and returns
503 with source.reason=source_unavailable, even though the reference's own empty fixtures return 200. Never
invent empty counts. #2318/#2319 supply separately reviewed producer snapshots.
The receipt stays qualified=false and #2316/#2248 stay open for those gaps.

The focused proof checks admin/observer reads, anonymous and specialized-token
denial, foreign origins, unsupported methods, real owner restart and private URL
refusal. It retains failed/unconfirmed fixture state and never consumes a live
operator root. Linux HTTP evidence and Windows native source checks are distinct;
an independent real packaged Admin proof belongs to #2317.

Only an actual integrated producer predicate may later prove pristine state as
producer_uninitialized. Missing/corrupt/unbound sources never imply freshness.
