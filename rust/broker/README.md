# Local Broker status transport

SPEC-2202 R5, #2217. The supervisor supplies already trusted configuration
and a private token. The only operation is an authenticated GET of the
management lifecycle status endpoint. No client URL, command, path or header
is accepted. The public result contains only readiness, key availability and
a bounded secret count. Transport errors carry no paths, headers or bodies.
The transport trusts the provisioned local endpoint. It does not authenticate
a local peer independently or discover credentials.

Explicit pipe, explicit Unix socket and operator IPC take precedence in that
order. Loopback uses the running port when available, otherwise the configured
port. Invalid explicit paths and foreign platform choices fail closed instead
of silently sending the token to a fallback. Only local pipe prefixes and
absolute Unix paths are accepted. TCP always connects to IPv4 localhost.
A single 100 ms to 30 s deadline covers connect through body completion.
Use five seconds for ordinary status reads. Response bodies are limited to
1 MiB. Redirects, invalid shapes and unrecognized outcomes fail closed.

Run locked cargo test against this manifest. The integration tests create
disposable peers with a synthetic credential. The reference comparison uses
the unchanged TypeScript selector and the selection example after npm build.
Gateway enrollment, peer identity, monitoring and other Broker operations
remain separate work under #2207. No live configuration is consumed.

The native lifecycle client also supports fixed resolve and writeback routes with
Broker-issued scoped leases. It rejects incomplete, duplicate or foreign refs and
correlation mismatches. Resolved values have no Serialize or Debug implementation.
The CLI issuer arguments remain fixed and operator-selected; no signing algorithm
is implemented here. Production reference Broker requires Unix sockets or Windows
named pipes with matching transport-bound leases.

`node rust/broker/tests/reference-lifecycle.mjs ABSOLUTE_REFERENCE_BROKER ABSOLUTE_NATIVE_EXAMPLE`
exercises the actual pinned reference peer with synthetic credentials and encrypted
disposable data. Build the `lifecycle` example first. This is protocol evidence;
Core consumer materialization, generation policy and restart integration remain
required by #2266. It does not qualify the full provider/migration acceptance lane.
