# Development · #2565 · Installed Linux CI

## C1 · Native runners
Under #2384 exercise #2564 on native Linux x64 and ARM64. Use only exact,
reviewed source commits for prior/current Core and CLI, the terminal and
trial drivers. Verify clean sources and host identity. Keep build tools
outside the private installed product. No credentials or publication.

## C2 · Receipts
Generate development pins from the locally built archives and fixtures.
Require the installed controller, altered-receipt controls and an exact
host/commit record. Retain only bounded success evidence in CI. Verify
actual x64 execution locally. Do not count an unexecuted host or treat
these source builds as public distribution or GA.
