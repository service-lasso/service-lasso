# Development · #2572 · Managed HTTP startup budget

Active under SPEC-2268 A and #2379. This bounded amendment replaces the 400 ms
per-probe startup cap only for declared HTTP response reads; it does not change
live observation or connection caps.

## H1 · Bounded owned readiness

Respect the declared HTTP response timeout within the existing six-second whole
startup deadline. Check the owned child during slow response reads so early exit
and cancellation are prompt. An absolute per-attempt deadline must not be
extended by trickled bytes. Preserve retry and interval semantics, TCP and
connection budgets, public contracts, rollback and owned-process cleanup.

## H2 · Proof

Use isolated generated service and HTTP fixtures and compare actual TypeScript
reference and native decisions for delayed success, strictly shorter timeout,
early exit, never-ready and trickled response. Exercise cancellation, retry,
whole deadline and rollback without extending the existing deadlines. Run
focused and broad readiness/lifecycle regressions and strict lint. No live
service, trust change, storage change, deployment or release claim follows.
