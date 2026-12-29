# SPEC-2459 · Generated management source identity

Active under SPEC-2202 R5–R7 and #2379. Tracks #2459 and the native #2452 equivalent.

## P1 · Closed source grammar

The released Linux Broker 2026.10.15-3590178 emits the literal
`management:create:broker_generated` for a management-created generated
record. Permit exactly that additional identifier in the operator inventory.
Keep existing valid one-namespace IDs. Refuse other multi-colon forms,
suffixes, paths, control characters, non-ASCII, overlong and ambiguous inputs.
Keep the closed six-field metadata projection. No value lookup or new authority.

## P2 · Proof

Test both grammars with malformed neighbors and existing positives. Exercise
the Rust version under #2452 with the real generated public inventory before
and after a Broker restart, role rejection, unavailable peer and a Core reopen.
Retain separate legacy and native qualification results.
