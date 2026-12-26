# Native MCP transports (#2382)

Active under #2249, #2379 and SPEC-2202 R5–R7.

1. Support the unchanged Streamable HTTP and stdio SDK transports. With
   SERVICE_LASSO_MCP_STDIO=1 reserve stdout for newline-framed JSON-RPC.
   Require the reference local credential, actor and client before opening
   a workspace. Accept only declared scopes and require service-lasso:read.
   Default to read and log summary. Never pass process credentials to a
   policy worker or use them as an HTTP login.
2. Bind all calls to the same bounded owner queue, policy decision and
   existing operation ledger. Scope combinations must not broaden authority.
   Require identical tool and resource descriptors, reject malformed requests
   before dispatch, keep notification frames silent and end ownership on EOF.
   Preserve ordinary supervisor event output when stdio is disabled.
3. Exercise real clients against generated workspaces without Node or Go in
   the product PATH. Prove discovery, reads, denied writes, guarded effects,
   cancellation, worker replacement, redaction and shutdown. Require both
   transport proofs for full qualification. Preserve remaining gaps explicitly.
   No live user data, production switch, promotion or release.

For stdio, require observed successful calls to all 29 descriptors. Confirm
guarded mutations, wait for asynchronous terminal results, verify setup output
and update state, and require the exact observed name set. Discovery, preview,
replay and failed execution alone cannot establish a successful mutation.
