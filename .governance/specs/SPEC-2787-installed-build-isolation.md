# Development #2787 · Installed rehearsal build isolation

## B1 · Source identity

For the native rehearsal in SPEC-2655 U1, give current Core, prior Core,
current CLI and prior CLI distinct Cargo target directories beneath the
fresh output. Keep the TUI build and test drivers separate. A prior source
checkout must never reuse current Rust artifacts with matching crate versions.

## B2 · Catalog probes and evidence

Place both current Core catalog probes in a dedicated target beneath that
same output even when the caller configured a shared target. Verify all four
builder arguments and the catalog invocation with a conflicting ambient
target. Exercise the current and previous source builds on native Linux x64.
Keep all source pins, installed behavior, host checks and receipt thresholds
unchanged. These development results grant no release authority.
