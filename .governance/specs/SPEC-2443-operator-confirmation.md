# Operator confirmation compatibility (#2443)

Active under SPEC-2202 R5–R7, #2379, #2248, #2382 and #2385.

## P1 · Preview boundary

Use the exact public action ID for the typed phrase. Replace underscores with
hyphens and append one space and 32 lowercase hex digits from fresh entropy.
Do not derive the phrase from a private execution verb. Keep comparisons
exact. A missing confirmation never approves a mutating operation. Retain
MCP metadata check as the existing non-confirming request-local path. Bind
step ID, force, actor, revision, expiry and receipt as before. Do not expose
internal role-only plans as new public endpoints or broaden grants.

## P2 · Effects and proof

Reflect only real effects of accepted actions. Compare mapped service
lifecycle, update and setup effects with the TypeScript reference. A standalone
artifact install does not materialize config, so retain its narrower effect
and track combined install separately. Fleet and Queue use their dedicated
public adapters. Preserve the MCP preflight vocabulary. Run a real gateway,
unchanged SDK and client validation, including wrong-action phrases,
unconfirmed checks, replay and no raw confirmation in durable state.
