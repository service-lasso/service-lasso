# Development · #2539 · Diagnostics redaction

## C1 · Native projection under #2272
Implement a bounded Rust JSON transformation for the bundle builder. Match
the reference key fragments, nulls, array shape, six value rules, ECMAScript
whitespace, CRLF and 40 nonblank line tail. Preserve original nonblank line
count. Mask multiline private blocks before clipping, including truncated
markers, even though the old line-wise projection misses these cases.
Reject unsupported size/depth without emitting a partial result. No reads
of user files, route exposure, storage changes or default selection.

## C2 · Evidence
Compare generated values and log lines to the built reference, exercise
boundary controls and run locked Rust checks. This slice does not qualify
the bundle endpoint, archive, Inbox event, permissions or #2379.
