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

## Input and output boundary

The initial explicit executable profile accepts literal subcommand tokens
only. Refuse switches, paths, selectors and tokens resolving to working
directory entries. Recheck before each launch, including after prerequisite
effects. Script, classpath, provider and config-file arguments need separate
input binding before support. Outputs must be regular files. The reference
creates field can also designate directories, which remain unsupported in
this bounded profile. Reject symlinks or other redirects in either case.

Manifests must explicitly declare setup.nativeSubcommandsSha256 for a
reviewed native subcommand binary. This pins the approved executable ABI
independently of step arguments. Refuse interpreter entry points, implicit
provider selection, unpinned programs and binary drift before launch.

## Stdio SDK restart replay proof

For #2261, use the real SDK stdio transport and generated setup fixture to
confirm a declared step, close its gateway session, then open a fresh gateway
on the same workspace and replay the identical confirmed request. Require the
original result and replay indication, reject reusing its binding with a
different step, and verify exactly one durable setup effect. Preserve the full
existing SDK inventory, earlier assertions and unqualified failure evidence.
This fixture-only test neither changes product behavior nor closes #2261.
