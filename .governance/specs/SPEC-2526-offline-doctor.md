# Development · #2526 · Offline Doctor settlement

## D1 · Closed profile
Under #2425 J2 introduce --inspect-settled-doctors as a separate read-only
gateway profile. Preserve the existing --inspect-journals v1 semantics, including fail-closed
restart handling. In the same committed snapshot lease validate the signed
command inputs, standalone and restart Doctor journals,
restart marker, minimum reader requirement and parent/child linkage. Reuse
the running owner's validators. Refuse unknown, active or ambiguous
effects. Report only fixed scope, generation, minimum reader version and
selectionAuthorized false. No recovery, startup, configuration or writes.

## D2 · Verification
Exercise true prepared and settled restart records, standalone phases,
malformed and missing links, cross-generation and reader drift, bounded
diagnostics and unchanged complete trees. Verify a generated package.
Other ledgers and actual reader selection stay independently gated.
