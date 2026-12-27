# Development · #2509 · Dependency readiness HTTP

## D1 · Authorized projection

Under #2272, #2248 and SPEC-2202 R5 serve the dependency diagnostic GET
on the native gateway. Only authorized Admin and observer reads may probe
local ports. Never forward raw manifests, logs, credentials or untrusted
health text. Use the same supervisor lifecycle, graph and readiness decisions
as the MCP tool. Return service identity, safe health, relationships,
blocking reason and global counters in the established REST shape. Use
actual process and provider observations. Keep unrepresented health and
endpoint profiles explicit. No bundle or event side effects in this read.

## D2 · Proof

Exercise generated loopback HTTP with reference and Rust owners, no JS
in the native execution path. Require positive reads, anonymous and role
denial, query handling, deterministic ordering, disabled and occupied cases,
dependency propagation, output redaction and confirmed teardown. No
production roots, release or live adoption. Retain broader diagnostic
gates. Independent review, signed pushes and protected postmerge proof.
