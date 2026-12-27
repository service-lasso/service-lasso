# Development · #2647 · Protected audit chain verification

## C1 · Prior writer
Under #2286 and #2250 before accepting the generated inventory, join dated
runtime and service JSONL members separately in lexical bucket order.
Require nonempty canonical day files, complete records, the expected chain ID,
ordered sequence and prior hash, unique IDs and valid hashes from the existing
bounded audit reader. Match appendAuditLine when clocks move backwards.
Keep Broker private JSONL validation separate. No raw output, alternate
source path, live enrollment, new authority or schema change.

## C2 · Refusals
Reject missing or malformed sources, bad dates, changed events despite a
matching inventory digest, reordered chains, cross-source substitution and
duplicate rows. Exercise the actual prior writer and reader and ensure
that a failed check cannot create an operator return. Preserve the original
generated files and full protected adoption gaps. Never claim existence
of a deleted tail without a separate trusted checkpoint.

## C3 · Previous metadata
The prior writer emitted four mixed-case metadata shapes. Admit only those
exact key sets with scalar values or a flat target ID list during protected
verification. Their ASCII and reference sort orders coincide. Keep native
append and general verification unchanged. Exercise both real source chains,
unknown keys and a digest-consistent altered row.
