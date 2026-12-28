# Development · #2498 · Stateless MCP HTTP

## H1 · Listener contract

Under #2274 and #2248, match the previous stateless GET and DELETE response
on /api/mcp including the Allow header. Do not allocate a session or open an
unsolicited event stream. Retain origin, host, ingress, ambiguous identity
and request limits before the method response. Honor explicit disabled and
invalid HTTP modes. An explicit read-only mode may never admit mutation
roles. Preserve the existing scoped native credentials when no mode is set.

## H2 · Evidence

Use disposable real previous and native listeners. Prove negative methods,
attempted stream resumption, fresh stateless POST reads after a disconnect,
denied missing identity, disabled mode and bounded shutdown. Include exact
receipts in unattended checks. Keep separate raw-log, Broker and other
reference groups open. Signed commits, distinct review, protected checks and
matching postmerge proof. No live state, promotion or publication.
