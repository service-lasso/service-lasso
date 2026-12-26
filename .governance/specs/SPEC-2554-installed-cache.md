# Development · #2554 · Cold operator staging

## C1 · Archived candidates
Use independently pinned Rust CLI and TUI development archives under #2384
and #2542. Route generated release metadata, checksums and actual pinned
archive bytes only through a test-build transport. Require exact URL and
size limits. Leave the production transport and catalog unchanged.

## C2 · Real cache and launcher
Require a fresh private cache, unavailable offline miss, real Rust installer
publication, offline reuse without transport, installed version and help
with PATH empty, and refusal after payload or source tamper. Keep failing
private roots. This is local archive evidence only, not public download,
platform matrix, promotion, production installation or GA.
