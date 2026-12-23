# Store rollback evidence (#2347)

Active under SPEC-2202 R7, #2209 and #2285.

## E1 · Required observations
Validate distinct bounded receipts from Echo including retired snapshots,
Echo TUI, local certificates, OpenObserve and startup rollback. Require
the supported Linux host, actual reader and change evidence, exact
refusals and the expected service-data declaration inventory. A missing
driver, duplicate or malformed JSON, silent success, changed disposition,
nonzero exit or unsupported format must remain unqualified. Never expose
raw responses, private paths, identifiers, keys or event data in summaries.

## E2 · Integration and proof
Use the #2324 collector after it lands. Reject omissions and substitutions
in tests and run all five actual generated rehearsals. Check and report
focused results separately from the general #2328 migration qualification.
Do not infer arbitrary lifecycle translation, adopt live data, publish
artifacts or qualify other hosts.
