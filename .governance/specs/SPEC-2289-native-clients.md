# Native client automation (#2289)

Active under SPEC-2202 R5–R7, #2253. Exercise all six package exports with
an explicit native test profile. The Rust gateway owns the loopback listener,
processes and state. JS remains an embedding client only. Keep existing
defaults and types for ordinary callers. Describe the distinct native handle
honestly, without fabricating a Node HTTP Server, monitor, or scheduled jobs.
Reject unsupported options and incomplete launch inputs before startup.
Require private generated roots, trusted absolute binary directories and
fresh in-memory credentials. Test unauthenticated and observer denials,
successful reads, restart and idempotent shutdown. Test real secret sentinel
scanning against both control inputs and native responses.

Run the actual catalog-pinned Admin UI in isolated headless Chromium using
checksum-verified artifacts and private browser tooling. Exercise login,
authenticated service inventory and session loss or recovery across restart.
Report machine-readable evidence without tokens. Fail on absent tooling,
unsupported platforms, missing outcomes and unexpected API failures.
Retain the broader client gate until previous-client semantics, supported
hosts and upgrade paths are proven. No production state, default switch,
publication or release.
