# SPEC-1869 — Operator v2 managed terminal attachment

Status Active. Development. Core #1869 and TUI #189.

TR-1. Expose authenticated loopback-only v2 metadata and bounded retained output
for a real managed terminal. Add an immutable random session identity per process
generation. Metadata has no PID, command, paths or raw errors. Reader leases are
memory-only, read-only by default, actor/client/service/session/runtime-bound and
expire within fifteen minutes and the underlying session lifetime.

TR-2. Input and process resize require an explicit separately previewed and
confirmed controller grant. Bind its one-use approval to the exact reader, actor,
client, service, terminal session and runtime generation. Reconcile the freshly
inspected service definition before every HTTP terminal call; a changed source
revision revokes its pending approvals and active controllers. Controller authority
expires within five minutes, is exclusive and is revoked by disable, detach,
expiry or a terminal generation change. A viewer never gains authority from a
legacy terminal bearer. Explicit input can never override a manifest readOnly.

TR-3. Reject unknown fields, noncanonical base64, invalid or unsafe cursors,
wrong credentials, changed actors/sessions/generations and remote peers before
stdin or resize. Input is bounded to 48,000 decoded bytes. Audit only event/count metadata;
never terminal data, lease secrets, confirmation phrases or raw errors. Leases,
output and transient approvals never enter durable operation or profile storage.

TR-4. Cursor output has bounded frames, next sequence, retained-start sequence,
gap and closed state. Retain final output after process exit until its bounded
lease/session expiry. Detach closes only the viewer and its controller grant.

TR-5. Use published digest-verified PTY helper and Echo service through real Core
on Linux, macOS and Windows. Prove read-only denial, explicit e/resize/q, wrong
and expired grants, final output, generation revocation and owned clean shutdown.
Unit tests cover controlled clock, ring eviction, cursor and secret redaction.
Existing v1 and protected qualification remain valid. TUI rendering owns bounded
local cells and prevents remote terminal controls affecting the host terminal.

## HTTP wire and admission

The service prefix is `/api/operator/v2/services/:id/terminal`.
All successful bodies use the normal operator/v2 envelope. The server validates
real immediate loopback peer and trusted request-local policy, permitted Host/Origin and an authenticated trusted
actor/client. Read paths require workspace:read and service:diagnose; OAuth also
requires service-lasso:read and service-lasso:logs:read. Input preview/enable,
input and resize additionally require service:start, operator profile and
service-lasso:lifecycle:write. No JSON body chooses actor, service or generation.

The viewer header is `x-service-lasso-terminal-viewer`; input and resize require
both it and `x-service-lasso-terminal-controller`. Tokens are opaque 43-character
base64url, stored only as hashes. Metadata never includes either token.

- GET prefix has no query. It returns serviceId, nullable sessionId, generation,
  availability, rows, cols, sequence, closed, readOnly:true and inputAllowed.
- POST /attach accepts exactly `{}`. It returns serviceId, sessionId, generation,
  leaseToken, readOnly:true, ISO expiresAt, rows and cols.
- GET /output permits only optional `after`, a canonical safe nonnegative integer.
  It returns serviceId, sessionId, generation, frames with sequence/dataBase64Parts,
  sequence (the continuation position), latestSequence (the session end),
  retainedStart, gap, closed, rows and cols. The caller drains a closed session
  while sequence is below latestSequence. Empty retained gaps advance the
  continuation to retainedStart minus one, so eviction cannot loop forever.
  Each frame preserves one native helper sequence and splits canonical base64
  into parts of at most 4096 characters. A page contains at most 16 frames and 64 KiB decoded bytes. A cursor ahead of
  the retained session is refused. Every read is session/lease-bound.
- POST /input/preview accepts exactly `{}` and returns serviceId/sessionId/
  generation, actionId terminal_input_enable, planId, finite effects,
  ISO expiresAt and confirmation required/id/phraseKey/expiresAt. Approval lasts
  at most 60 seconds. One new preview replaces the reader's prior preview.
- POST /input/enable accepts exactly planId/confirmationId/confirmationResponse.
  The one-use match returns serviceId/sessionId/generation, controllerToken,
  readOnly:false and ISO expiresAt. It is capped by the reader expiry and five
  minutes. Exclusivity includes the legacy v1 writable attachment.
- POST /input accepts exactly dataBase64, canonical padded base64 of 1..48000
  bytes. Return serviceId/accepted:true/byteLength. POST /resize accepts exactly
  integer rows/cols, each 1..1000, and returns serviceId/resized:true/rows/cols.
- POST /input/disable and /detach accept exactly `{}` and return respectively
  serviceId/readOnly:true or serviceId/detached:true. Both immediately release
  that reader's control reservation. Detach does not stop the managed process.

All success status codes are 200. Typed refusals follow the current v2 finite
error envelope: invalid_request 400, authentication_required 401,
permission_denied 403, binding_stale or confirmation_required 409,
dependency_blocked 422, limit_exceeded 429. Viewer capacity is 256 per runtime.
No controller or approval enters durable state. Close/restart revokes input;
unchanged closed session permits final output until its reader/session expiry.

The Core route dispatcher checks immediate loopback, Host/Origin and exact header
cardinality in addition to its caller's authenticated role/scope checks. Every
POST uses the existing duplicate-key rejecting JSON reader capped at 65536 bytes;
its body-size refusal maps to finite 400 limit_exceeded. Input/resize audit records
are bounded request-count metadata. After awaited audit, reload only the service
manifest and canonical service root, reconcile its source hash and check the
current terminal declaration before the synchronous managed-session reservation
check and pipe write. A source edit during audit cannot inherit old control.

Fresh declaration reads must remain under the canonical services root admitted
by Core and the exact direct-child service ID. Reject redirected/special roots or
manifest files, compare the opened manifest identity with its pathname and check
the service directory again after reading. Include held directory identity in
the source revision so same-path root replacement revokes prior approvals and
controllers. An explicitly disabled terminal refuses output; a configured stopped
terminal still permits its unchanged session's final output, and detach remains
available for cleanup.

The native session captures its proven runtime generation, canonical workspace,
canonical service root and directory identity before spawning the helper. Each
v2 owner is initialized for its API runtime's matching canonical roots/generation.
All lease and dispatcher work must match this actual process provenance as well
as the viewer identity. A service-ID match alone grants no attachment to a child
owned by another embedded API. Missing provenance admits no v2 lease; existing
v1 ownership behavior stays available to its current callers.

An authenticated source-admission failure immediately releases that service's
pending input approvals and active v2 controller. Repairing or restoring the
source permits fresh inspection but never resurrects the previous control grant.

The OS-private launcher bearer admits terminal viewer/controller transport headers
only on their exact v2 terminal leaf and HTTP method. Decoded service IDs pass the
normal portable service-ID validator. Viewer is admitted on GET output and POST
preview/enable/disable/detach/input/resize; controller is admitted only on POST
input/resize. All proxy, forwarding and unrelated internal headers remain denied.
Native Linux HTTP proof must acquire the acknowledged private session and use it
through actual attachment, output, confirmation and input; metadata alone is not
proof of no-copy authentication for a live terminal.

TR-5 required-suite regression: retain only explicitly selected Echo ports and
canonical verified Echo/Node artifact URLs/checksums across committed reseeding.
Custom manifests never supply new deletion declarations to ordinary demo reset.
Default canonical smoke still refreshes committed inputs; absent/empty/partial
custom roots still seed. Prove external sentinel preservation and symlink refusal.
Keep real install/config/start/health/setup/shutdown assertions, require actual
action success and running state, and report only closed failure phase/class/count
metadata. Preserve the original hosted failure without asserting an unknown cause.
