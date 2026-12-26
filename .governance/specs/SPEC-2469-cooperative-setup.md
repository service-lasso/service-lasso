# SPEC-2469 · Cancellable operator setup
Active under #2250, #2261, #2413 and #2379, with Rust TUI #374.

## S1 · Owner and delivery
A selected Admin setup returns its durable accepted root before long work
completes. Only the confirmed plan selects service, dependency order, step
and binding. Preserve MCP setup. Reuse production task custody and bound
admission to one setup. Preserve lease, outputs and ifMissing policy.

## S2 · Settlement
Revalidate declaration and private run before each effect. Retain custody
through descendant cleanup and EOF. Only the matching actor may cancel.
No subsequent step on cancellation, timeout, failure, drift or uncertainty.
Refuse conflicts, never replay lost effects, report owner loss as unknown
and require shutdown drain.

## S3 · Evidence
Test actual gateway and Rust client with long parent plus descendant,
success, cancellation, lost replies, actor mismatch, replay, outputs,
timeout and restart in generated workspaces. Preserve original setup,
MCP and command assertions. No live adoption or release.
