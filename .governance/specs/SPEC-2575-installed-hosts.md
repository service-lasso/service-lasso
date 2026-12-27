# Development · #2575 · Native installed operator routing

## R1 · Candidate qualification
Under #2384 build immutable Core, CLI and TUI revisions on each matching
Linux, macOS and Windows x64 and ARM64 host. Use clean source, actual
packagers, exact version and image checks, independent pins and generated
catalog copies. Use the existing local archive transport only in the Rust
catalog test. The Windows ARM64 TUI entry is a private test projection,
never a change to the public catalog or release availability.

## R2 · Behavior
Launch both verified clients from the real Rust dispatcher with an empty
PATH. Verify help and exact version, cold absence, altered executable and
altered archive refusals. Require unchanged sources and payload identity.
Fail on missing participants or skipped proofs. No production qualification,
live recovery, platform substitution, promotion or new operator authority.
