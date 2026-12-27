# Development · #2581 · HTTP MCP discovery

## M1 · Contract and authority
Under #2248, #2249 and #2382 serve GET /api/mcp/info with existing loopback
origin and operator authentication, no request body, action or state write.
Never grant an HTTP operator role to MCP credentials. Keep the native
anonymous refusal. Omit tools, resources and templates unavailable from
the admitted profiles. Preserve disabled (404) and invalid (503) decisions.
Project only the count from current inventory. The SDK field describes
wire compatibility, never a required product dependency.

## M2 · Behavioral comparison
Use actual isolated native and reference HTTP listeners. Compare guarded
and read-only metadata with the admitted tools/list, resources/list and
resources/templates/list responses. Include absent and narrow credentials,
denials, altered origins, query handling, no secret or path reflections and
clean shutdown. Require this independently in acceptance. No user workspace,
deployment, host trust, GA or release.
