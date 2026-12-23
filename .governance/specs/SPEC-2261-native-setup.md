# Native declared setup execution (#2261)

Active extension of SPEC-2202 R2/R5, #2252 and #2249. Only a declared setup
step ID for the chosen stopped service may be requested. The caller supplies
no program, arguments, cwd or environment. Execute an explicit manifest
executable and argv under existing process custody. No shell, implicit PATH
lookup, host trust store changes or ad hoc script parsing. Bound execution
and input. Resolve local prerequisites in dependency order. Validate paths
and output presence. Unsupported policies must fail before any effect.
Use the existing workspace lifecycle lease and refuse ambiguous retries.

Exercise real short-lived programs, early success, nonzero exit, timeout,
dependency ordering, missing output, invalid selectors, cycles, path refusal,
repeat behavior and shutdown. Bind a scoped configuration-role MCP request
to exact step, revision, operator, confirmation and idempotency. Prove
operation status and replay over SDK and keep unsupported provider policies
visible under #2252. Disposable services only, no production effects.
