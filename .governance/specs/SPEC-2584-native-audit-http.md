# Development · #2584 · HTTP lifecycle audit projection

## A1 · Read boundary
Under #2248 / #2250 support authenticated GET /api/audit for admitted
operator and observer identities. Exclude MCP-only credentials, viewer
ingress and anonymous callers. No write, new role or additional journal.
Use the same verified durable lifecycle projection as MCP, with a distinct
REST envelope, source, chain status, redaction, no-store and pagination.
Keep unrelated login and historical external file sources explicitly open.

## A2 · Generated differential
Compare reference query, filtering, ordering, page counts and cursor behavior,
with generated identities and isolated effects, restart, wrong roles and method
refusals. Never return raw receipts or promote focused lifecycle parity to
complete audit coverage. Keep existing MCP behavior.
