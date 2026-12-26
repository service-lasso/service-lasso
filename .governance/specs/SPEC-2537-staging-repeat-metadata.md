# Development · #2537 · Repeat release metadata verification

## C1 · Scope
Under #2193 and #1716 the second install repeats release lookup for checksum
asset selection, even when the verified archive is already cached. Both
staged installs receive the same optional in-memory release metadata option.
Never put it in child environments, archive requests, arbitrary origins,
diagnostic output, generated metadata or files. No changes to credential
selection, product resolution or the catalog. No promotion or release.

## C2 · Evidence
Reproduce the dropped option on repeat installation with synthetic metadata
authorization and a local controlled provider. Check cold and warm metadata,
archive reuse and verification, redaction and unauthenticated behavior.
Retain all genuine bounded and bundled archive tests and ordinary CI.
The stage alone cannot establish the response status of historic failures.
