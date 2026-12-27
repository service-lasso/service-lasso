# Development · #2454 · Native CLI baseline bootstrap

## B1 · Admission and ordering
Map SPEC-2383 L2383-1/3/5/6 and #2379. Only explicit checkout start or
restart may request the fixed CLI baseline. Catalog-only installs, serve,
stop and durable autostart remain distinct. Validate the entire discovered
inventory and all twelve required IDs first. Reuse the engine global order,
filter after ordering, and respect disabled nonproviders, host selection,
setup restrictions and existing lifecycle observations. No extra root,
PATH search, network grant, StartAll, policy change or fallback.

## B2 · Execution and recovery
Under the existing supervisor, use already admitted install, config,
declared setup and managed start in that order. Re-read state after each
effect. Journal generation, revision, ownership and exact before-images
before writes. Compensate only verified owned effects in reverse order on
partial failure or interruption before retry. Preserve unrelated processes,
credentials, foreign edits and unverified or ambiguous state. Fail closed
for unsupported providers, missing pins or unproved transaction paths.

## B3 · Evidence
Compare with the TypeScript reference for the baseline, ordering, skips,
missing/cyclic dependencies, setup and prior state. Require actual paired
success, late failure, hard interruption and fresh-generation recovery
before claiming parity. Planning alone cannot authorize writes, default
transition, live migration, publication or GA.
