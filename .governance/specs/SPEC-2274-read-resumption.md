# Read continuity and revocation (#2274)

Active under #2248, SPEC-2202 R5–R7. The reference MCP transport uses
stateless Streamable HTTP with no session generator. Operator logs use
bounded, snapshot-bound cursor pages. Do not claim an unsolicited push
subscription or treat the Broker events alias as an EventSource.
Exercise real loopback disconnect and fresh-connection resumption across
policy worker death, verify ordered pages without duplication, denial on
logout and cross-stream or new-run cursors, limited output and healthy
reads after an abandoned response. Prove control of the same live service
and bounded teardown. Retain outstanding raw log routes, provider-specific
events and extended host qualification until independently exercised.
