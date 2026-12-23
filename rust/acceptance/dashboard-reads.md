# Focused dashboard observability

After #2263's shared HTTP fixtures land, build the native binaries and reference,
then run `node rust/acceptance/dashboard-reads.mjs ABSOLUTE_BIN_DIR`.

Two real generated listeners compare declared network endpoint order, port
aliases, static URLs, health metadata and empty endpoints. No fixture service is
started and no metadata URL is contacted. Unknown environment selectors, unsafe
URLs or unsupported endpoint kinds refuse the network source before policy IPC.
Only fixed public port selectors and SERVICE_ID are resolved; general variable
and secret resolution remains outside this profile.

The runtime-instance response explicitly scopes its collection to the current
verified supervisor. Its session identifier changes after gateway restart. PID,
API endpoint, version and observed start time are real; global registry state,
reference generation identity, paths and expiring lease metadata are unavailable.
The collection's zero stale/unknown counts describe only that verified current
owner, never other workspaces or a global instance registry.

Missing/uninitialized metrics and Inbox sources return 503 with an unavailable
source marker, even though the reference's own empty fixtures return 200. Never
invent empty counts. #2318/#2319 supply separately reviewed producer snapshots.
The receipt stays qualified=false and #2316/#2248 stay open for those gaps.

The focused proof checks admin/observer reads, anonymous and specialized-token
denial, foreign origins, unsupported methods, real owner restart and private URL
refusal. It retains failed/unconfirmed fixture state and never consumes a live
operator root. Linux HTTP evidence and Windows native source checks are distinct;
an independent real packaged Admin proof belongs to #2317.
