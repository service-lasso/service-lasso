# SPEC-2411 · Native operator configuration

Active under #2411, #2379, #2270, #2248 and SPEC-2202 R5–R7.
The unchanged operator-v2 form and patch handlers are the comparison source.

## F1 · Projection and parsing

Project only the 18 declared scalar selectors with their reference order,
constraints, nullable values, availability, definition revision and model epoch.
Keep denied writes readonly and never expose unprojected manifest objects.
Reject unknown properties, duplicates, unsupported operations, undeclared
selectors, invalid UTF-8 byte lengths, unsafe integers and malformed parents.
Preserve all unrelated manifest content. Reference Core issues no catalog
grants. Return an empty catalog list and reject all unissued handles. Future
collection support must bind slot, entry, target and source handles to one
revision, service, actor, model epoch and operation without substitution.

## F2 · Trusted execution

Use the existing policy worker for route classification only. Keep private
draft content in the supervisor. Require explicit writable-catalog authority,
a stopped service, the exact current version and a guarded confirmation bound
to actor, service, draft, generation, epoch and expiry. Validate the full next
inventory before a write. Recheck authority at commit, preserve durable replay
and backups, and verify actual scalar readback before reporting success.
Never infer effective values or catalog targets from paths.

## F3 · Evidence

Compare generated forms and edits with unchanged reference functions. Exercise
the real private HTTP supervisor, clients, stale and denied edits, expiry,
replay, restart and postcondition checks. Keep missing capabilities unqualified.
Use disposable data only. No release or live migration.
