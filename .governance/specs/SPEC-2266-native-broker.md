# Native Broker-backed lifecycle (#2266)

Active extension of SPEC-2202 R4/R5 and #2252. Keep Broker protocol ownership
in rust/broker and native process custody in Core. A declared Broker service,
operator-owned disposable credentials and a scoped Broker-issued launch lease
must precede resolution or writeback. Never search ambient credentials or create
a general HTTP proxy. Use exact closed routes, loopback/OS IPC selection, bounded
requests/responses and one total deadline. Correlate request IDs, owner/service,
refs and outcomes. Never persist resolved launch values, return them in public
status/log/audit payloads, or include them in diagnostic errors.

Compile imports, exports, generation, accessPolicy and writeback from the current
manifest before effects. Reject inconsistent service/workspace/grant/ref/operation
scopes and unknown policies. Required imports fail closed; optional absence does
not satisfy a required input. Generate missing declared producer values through
Broker operations without overwriting existing values. Rotation requires exact
scope and explicit native authorization, then restart declared affected consumers
with a fresh lease/value. Keep uncertain effects unreplayed and retain custody.

Prove against the exact pinned reference Broker release using only automatically
created disposable roots, identities, encrypted store and services. Exercise cold
and repeat generation, required/optional imports, policy and expired/replayed
lease denials, writeback, rotation/restart and redaction. Focused protocol fixtures
cannot qualify the full #2252 lane. Keep aggregate acceptance nonzero until real
native Core consumer behavior and both-host checks are present. Core integration
follows #2265 and bounded task-output custody follows #2261. No host trust changes,
live state adoption, publication or release.
