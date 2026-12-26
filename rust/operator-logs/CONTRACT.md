# Native operator log pages — SPEC-2202 R5 / #2215

Development contract before implementation. Port the timestamped captured JSONL
projection in src/runtime/operator/v2-logs.ts without runtime JavaScript.
`build_page` takes explicit service/run/generation/roots/query/time and a bounded
captured window. The caller performs trusted file custody; this library never
reads a caller path. Retain source identity, full file size and byte offset for
revision and stale cursor checks. Maximum window is 1 MiB. Only newline-committed
records with canonical UTC millisecond timestamps and stdout/stderr levels count.
Redact roots, diagnostics patterns, assignments and controls before search and
4096-byte UTF-8 truncation. Page at most 50 rows, 240000 row wire bytes; cursor
expires after 60 seconds. Errors carry only stable public codes/messages.

Native process rings have no captured timestamps or reliable combined ordering.
`project_rings` accepts separate stdout/stderr bytes and dropped counters and
returns separately identified redacted text with truncation flags (withhold a
stream with dropped bytes, invalid UTF-8 or an incomplete last line), never invented
operator rows. `rings_page` rejects these rings as source_unavailable, until the
supervisor supplies timestamped committed records. Gateway can display the safe
ring projection through an explicitly separate contract; it must not pass raw
rings to policy workers. No native endpoint compatibility claim follows from
this isolated projection; #2207 owns integration.

Evidence: native tests cover paging, stale/invalid cursors, redaction-before-search,
UTF-8 and committed boundaries, malformed timestamps/JSON, bounded input and real
captured child output. A Node-only development differential test compares complete
wire pages to the unchanged TypeScript reference, including identities/cursors.
Linux and Windows CI run native tests. No release or live workspace changes.

Security tightening relative to the reference: controls are removed before secret
recognition, private-key blocks are redacted across captured records, and a tail
window with a missing prefix fails source_unavailable because it can start inside
a private-key block. Raw rings with key markers are withheld in full. These
intentional fail-closed differences do not establish reference bug compatibility.

Bearer recognition is conservatively case-insensitive, accepts both separated
and joined nonempty credential forms after control normalization, and consumes
all trailing base64 padding. This prevents normalization from hiding the scheme
separator. Joined and short forms and differently cased schemes can be withheld
where the TypeScript diagnostic heuristic would preserve them. Search always
runs after this stricter projection. No capture contract or runtime authority
changes are needed for this correction.
