# Full migration evidence (#2324)

Active under SPEC-2202 R5–R7. The full controller must check actual JSON
results from the HTTP, operations, scheduling, provider and client drivers.
Require one bounded, unambiguous object from the launched driver. Reject
wrong suite identity, failure, a nonzero exit, focused mode, invalid proof
shape or outstanding cases. HTTP must match the current reference digest.
Require positive case counts for each suite, including client reads, recovery
and catalog evidence. Never promote an empty, missing or malformed receipt.

Keep high-level counts, process outcome and explicit blocker categories in
the JSON summary even when a suite fails. Exclude arbitrary values, paths,
credential material and raw subprocess output. Preserve existing independent
focused runs and SDK coverage. Verify negative controls and real partial
receipts. No product runtime dependency, adoption decision or release change.
