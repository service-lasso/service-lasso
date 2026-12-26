# Owned task terminal outcomes (#2309)

Active · Development · Consumers #2278 / #2280 · Prerequisite #2302

## R1 · Responsive ownership

Expose a distinct owned one-shot task handle. Starting returns a controller
handle; supervisor polling and cancellation requests do not wait on custody IPC.
One controller exclusively owns the custodian and input lease through completion.
Bound task deadlines to 300 seconds. Preserve the existing success-only task API.
HTTP/action orchestration remains with #2278/#2280; no route changes belong here.

## R2 · Definitive terminal outcomes

Return Running until there is an observed terminal outcome. The terminal DTO
carries observed optional exit code, deadline/cancellation cause and private
bounded stdout/stderr. It implements neither Debug nor Serialize. Nonzero exit
is an observed terminal failure, not an invented transport error or successful
command. Never synthesize an exit code from cancellation, signal or timeout.
No terminal bytes are released until authoritative descendant teardown, pipe EOF,
complete bounded capture and successful custodian confirmation. Launch, protocol,
IPC, capture/cleanup ambiguity remain typed failures with retained custody evidence.
Cancellation request acceptance is distinct from confirmed terminal cancellation.

## R3 · Proof and sequencing

Implement after the reviewed #2302 output prerequisite lands on develop; do not
copy or modify that frozen candidate. Use isolated generated real process fixtures
for zero/nonzero exit, timeout, cancellation during launch/run/teardown, output
overflow, failed custodian and live inherited-pipe descendants. Prove supervisor
poll/cancel remain responsive and owned cleanup completes, preserving ambiguous
state on failures. Distinct exact-head review, applicable Linux/Windows hosted
gates, normal develop merge and matching postmerge proof remain required.
No live operator state, host trust mutation, deployment or release.

## Metrics source prerequisite

Expose an authoritative stop_snapshot after descendant teardown, successful
custodian exit and bounded output-reader EOF confirmation; retain stop as the
idempotent compatibility wrapper. Count nonempty LF-delimited stdout/stderr rows
before any bounded-window eviction, suppression or redaction. Remove one CR only
immediately before LF; count a final nonempty fragment exactly once at definitive
EOF. Standalone CR and whitespace rows count. Track each stream EOF and checked
JS-safe overflow/completeness independently; gaps and unsupported PTY accounting
remain unavailable. Counters contain no text and never derive totals from tails.
Prove overflowed/suppressed windows, split CRLF, final fragments, forced teardown,
read failure and genuine process EOF. Coordinate shared custody/request changes
against reviewed #2302 and #2329 using an isolated integration overlay first.

Count logical source records independently of nonempty lines: each LF terminates
one record, including blank LF/CRLF records, plus a nonempty final fragment at EOF.
Keep checked per-stream record totals so combinedEntries never infers from tails
or sums the differently defined nonempty-line counts.

## Controller timing

Record worker-begin and confirmed-finish wall epoch milliseconds plus monotonic
elapsed milliseconds in the controller, before publishing the terminal outcome.
Exclude actor polling delay and worker scheduling delay; include native launch,
execution and cleanup. Wall fields remain unavailable if the host clock is outside
its valid range. Ambiguity errors never manufacture terminal timestamps. Keep
prior immutable consumer heads available; this is a separate additive follow-on.
