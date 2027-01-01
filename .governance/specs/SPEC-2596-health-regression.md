# Development · #2596 · Health regression summaries

## R1 · Measured history
Under #2272 and #2540 accept bounded bytes only for the specified catalog
service. Validate the previous writer's transition identity, canonical UTC
millisecond timestamps, status, type and reason. Preserve input order at
equal timestamps. Count adjacent status changes, select earliest failure
and latest state, and aggregate in reference order for canonical lowercase
catalog IDs. Reject duplicates, ambiguous histories and over-limit inputs.
Do not project caller-supplied detail, paths, endpoints or environment data.
At most 50 transitions and 128 KiB per service, 256 services per summary.

## R2 · Differential proof
Use the actual reference writer and both summary functions with generated
temporary histories and the Rust example. Include selection, empty, all
healthy, recovered, flapping, out-of-order, ties, truncation and refusals.
Require no raw detail or target spill. Keep file authority, archived log
coverage, public route wiring and live persistence separately gated. No
new workspace format, replacement writer or adoption.
