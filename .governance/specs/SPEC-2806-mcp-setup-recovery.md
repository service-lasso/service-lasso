# SPEC-2806: Guarded MCP setup status after supervised recovery

Active / Development. Issue #2806 under SPEC-2261 and #2379.

S1. When an MCP-originated setup remains `unknown_after_crash`, no setup run is
active, and no other Doctor, restart or command owner is active, allow only its
original authorized configuration binding to perform guarded MCP operation list
and status reads through the busy fence. Operator-selected setup records do not
grant MCP access. Retain the existing
own-binding projection: the public MCP operation remains `failed` with its
existing explicit unknown-after-supervisor-exit summary; durable status remains
`unknown_after_crash`. Other roles and other operations retain existing checks.
S2. Permit a configuration-profile setup execute request past that fence only
when its idempotency key resolves to an existing same-binding, MCP-originated
unknown setup record and no setup run is active. The existing confirmation, step and fingerprint comparisons must still
run; an exact replay returns the existing non-mutating result, and a changed
binding is refused. Never admit a new execution, clear unknown state, change
ownership, exempt arbitrary tools/call, or relax direct unclean reopen.
S3. Exercise an isolated real Streamable HTTP MCP SDK client across verified
owner loss and supervised resume: own list/status, exact replay, changed step,
changed identity and new execution refusal, and unchanged single durable
effect. Retain operator, command and Doctor controls and distinguish direct
stdio refusal from supervised HTTP. The clean stdio replay work in #2786 remains
separate. Independent exact review and native checks are required.
