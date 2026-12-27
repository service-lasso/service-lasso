# Development · #2605 · Resolved provider metadata

## M1 · Read-only MCP graph
Use the Rust graph’s existing version selection and explicit pins for
MCP list, service and dependency reads. Return resolved dependencies,
reverse edges and safe provider requirements. Keep private values out of
responses. Do not fabricate a successful binding for missing or ambiguous
candidates. A graph error must not prevent unrelated Core health reads.
No change to permission checks, writer authority, or service execution.

## M2 · Evidence
Exercise the real SDK with a generated catalog, actual gateway and worker,
empty product PATH and no started services. Check implicit and pinned
providers, disabled candidates, reverse edges, tool and resource agreement,
redaction and refused unresolved bindings. Compare the previous graph.
