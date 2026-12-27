# Development · #2632 · Compatibility Inbox reads

## I1 · Current facts
Under #2248, #2379 and #2430 serve only the authenticated workspace
read aliases GET /api/operator/inbox and GET /api/inbox. Keep review
writes on their existing protected routes. Use closed native message
summaries for title and summary, stable native row IDs for deduplication,
and existing creation timestamps. No private details, derived URL,
command or action grant. Never infer item identity from a service alone.
Use only current owner rows and recent durable review receipts checked
against the lifecycle ledger. Refuse inconsistent views and read or
hidden state without supporting times. Never invent a transition time.
No new fields in storage or broader trust. An empty initialized view
may use the observation time, matching previous empty-state behavior.

## I2 · Compatibility
Match the previous visible and hidden filter groups, enum selectors,
offset, limit and pagination, and Service Admin message mapping and
unfiltered counts. Keep the order deterministic by newest update.
Bound responses and fail closed on unavailable history. Preserve
existing v2 capabilities and their separate authorization checks.

## I3 · Automation
Compare generated projections against both previous TypeScript functions
and real Rust HTTP reads. Verify hidden, read, unhidden and restarted
observations, invalid inputs, denial, missing history and no side effects.
No projection from a live user workspace, publication or adoption.
