# SPEC-2316 · Truthful native dashboard observability

Active · Development · bounded child #2355 under #2316 / #2248/#2289 · SPEC-2202 R5

## D1 · Closed authenticated reads

Add GET /api/runtime/instance, /api/metrics, /api/network and
/api/operator/inbox/counts. Preserve the reference response wrappers, query
handling and workspace-read decisions. Native administrator and observer may
read; anonymous and specialized capability identities do not gain access.
No mutation or acquisition follows from these endpoints. The supervisor projects
only closed public metadata before policy IPC; host paths, commands, secrets,
credential-bearing URLs and arbitrary native state never cross that boundary.
Resolve public endpoint bind/port selectors and derived safe URL selectors only from closed admitted endpoint
definitions and explicit declared port values. The exact public catalog identity
`@secretsbroker` is permitted as a service ID only; its exception never admits
private markers in labels, URLs, port names or other free-form metadata. Never use environment or secret
resolution to make a network metadata source appear available. Declared defaults
are metadata, not proof of a running listener or allocated runtime port.
Normalize the selected legacy healthcheck exactly as the reference manifest
reader does, including provider preference for a required non-process check.

## D2 · Truthful provenance and unavailable sources

Project verified current supervisor/session and admitted service/network facts.
Distinguish a current-owner view from a global reference instance registry; do
not invent registered generations, leases, stale-owner counts or OS identities.
Metric totals must come from real native lifetime counters and log records, not
bounded-window inference or zeros for missing history. Inbox counts require an
initialized owned durable ledger, not absence of a file or reference adoption.
An unsupported, missing, ambiguous or corrupt source returns a fixed 503 with
its source explicitly unavailable. Empty success is valid only for a verified
initialized empty source. Validate producer availability before iterating services,
including a catalog with no services; an empty collection cannot bypass missing,
pristine or corrupt producer classification. Nullable fields and narrow provenance describe partial
native projections; they do not establish full reference-schema parity.

## D3 · Independent producer dependencies

Keep #2316 open until native lifetime metrics (#2318) and Inbox ledger (#2319) producers have
separately reviewed durable schemas, real populated/empty event proofs, restart
and failure behavior. API projections may land as a bounded baseline with
explicit unavailable-source responses. Do not add invented fixtures or an HTTP
state seeding endpoint to disguise a missing producer.

## D4 · Real comparison and qualification

Use generated private catalogs, native owners and real HTTP reference listeners.
Compare supported shapes/ordering and verify populated/empty current data,
role/origin/header denials, unknown inputs, redaction and unavailable-source
responses. Reuse #2263's bounded listener fixtures after landing. Exercise the
actual packaged Admin via #2317's independent Chromium controller; a stub browser
or pure projection unit test does not establish installed client behavior.
Full #2248/#2289 qualification remains red for producer and profile gaps. No
live workload, host account modification, release or default cutover.

### Bounded baseline delivery (#2355)

Land the verified current-owner instance and declared network reads separately
from producer integration. Unbound metrics/Inbox sources return the fixed
source_unavailable reason; producer_uninitialized is reserved for a genuine
producer predicate proving pristine provenance. Missing or empty inventories
never substitute for that proof. Keep parent #2316 open for both producer
bindings, global registry and general variable resolution.

### Inbox producer integration (#2316)

D2–D4 bind the existing owned `Runtime::inbox_counts()` snapshot to the
closed HTTP projection. Reads never initialize or repair the producer; missing,
corrupt, degraded and uninitialized snapshots remain `source_unavailable`.
Verify initialized empty and real lifecycle-populated snapshots over authenticated
HTTP, restart and unavailable controls; preserve role decisions and redaction.
The broader #2316, #2319 and #2317 obligations remain open.
