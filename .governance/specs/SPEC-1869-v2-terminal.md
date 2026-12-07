# SPEC-1869 — Operator v2 managed terminal attachment

Status Active. Development. Core #1869 and TUI #189.

TR-1. Expose authenticated loopback-only v2 metadata and bounded retained output
for a real managed terminal. Add an immutable random session identity per process
generation. Metadata has no PID, command, paths or raw errors. Reader leases are
memory-only, read-only by default, actor/client/service/session/runtime-bound and
expire within fifteen minutes and the underlying session lifetime.

TR-2. Input and process resize require an explicit separately previewed and
confirmed controller grant. Bind its one-use approval to the exact reader, actor,
client, service, terminal session and runtime generation. Controller authority
expires within five minutes, is exclusive and is revoked by disable, detach,
expiry or a terminal generation change. A viewer never gains authority from a
legacy terminal bearer. Explicit input can never override a manifest readOnly.

TR-3. Reject unknown fields, noncanonical base64, invalid or unsafe cursors,
wrong credentials, changed actors/sessions/generations and remote peers before
stdin or resize. Input is bounded to 64 KiB. Audit only event/count metadata;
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
