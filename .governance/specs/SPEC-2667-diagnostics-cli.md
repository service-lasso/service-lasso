# #2667 · Canonical diagnostics preview invocation and rendering

Development; owner cli110. Parent #2466; dependencies #2616 and canonical routing
#2656. No new Runtime, filesystem source, writer/output, release or default authority.

## D1 · Bounded canonical invocation

Prepare a dormant adapter for `diagnostics bundle [serviceId|baseline] --preview`
and the existing `--dry-run` alias. Match actual public Node CLI scope selection,
separate option values, repeated last-value roots, JSON selection and malformed
invocation behavior. Bound argv count, individual bytes and aggregate bytes before
projection; reject raw invalid UTF-8 without panic or echo. Full global help,
version and unrelated flags remain outside this bounded adapter. Canonical parse
and missing-preview failures return 1; unavailable observations, quotas and output
delivery failure return 2. Do not execute a shell, command, export or archive writer.

## D2 · Bind facts to invocation

Reuse the exact reviewed #2616 pure `diagnostics_preview` projection rather than
reconstructing it. Bind selected scope and resolved services/workspace roots to
the supplied bounded observations before rendering. Root resolution is lexical
metadata only: explicit options, then explicitly observed environment, then
explicit packaged defaults, with JavaScript trim/blank behavior and POSIX resolve
on the generated Linux proof. An unknown environment/default is unavailable when
needed, never silently replaced by this process's ambient state. Parent traversal
collapse in this pure binding grants no filesystem admission. No filesystem,
process, environment, clock or network capture is introduced by the adapter.

Require complete typed metadata; a null/missing source cannot imply empty services,
absent logs, zero history or readiness. Preserve all #2616 service/key/path/count,
privacy and JSON bounds. Serialize the actual requested JSON or text response
completely, check the whole emitted response limit, then write and flush. No
partial success on prior parse, binding, source or quota refusal.

## D3 · Existing API admissibility remains explicit

The trusted same-workspace diagnostics API currently advertises `native-current`
and unavailable legacy paths/archived logs. It omits the canonical preview's full
runtime roots/version and complete service/stdout/stderr history totals. It also
records an existing DiagnosticsCompleted Inbox fact. Do not infer those fields,
promote current-stream excerpts to archived history, or call the route as a pure
source probe. Reuse observations only when the existing owner supplies the complete
required facts under its established authority; missing capabilities keep live
canonical output unavailable. No new endpoint, registry, path, environment override,
source constructor or implicit acknowledgement is selected by this work.

## D4 · Actual public comparisons and normal delivery

Use a generated-only example with closed bounded stdin observations and actual
argv. Build the unchanged public reference separately; compare real CLI JSON,
text and process exit across scopes, preview/dry-run, root precedence, whitespace,
option-looking values and malformed invocations. Keep generatedAt an explicitly
captured reference observation, not a native live-clock claim. Exercise wrong
scope/root bindings, unknown observation/default/environment, secret-bearing extra
fields, input/output/argv quotas, invalid UTF-8 and broken output. Retain failed
roots and exact source/binary/reference pins; distinguish generated metadata proof
from live observation or installed routing. Keep all other queued heads stable.

Sign and immediately push changes, obtain distinct exact-head review, run required
checks and normal dependency-aware develop integration, then verify postmerge and
close the issue/worktree with retained evidence disposition. Parent #2466 remains
open for source, full CLI, installed/default and host acceptance not covered here.

## Preparation checkpoint

The dormant invocation adapter and Linux example reuse #2616 metadata projection,
parse preview/dry-run, bind optional scope and explicit/environment/default root
facts without ambient capture, and bound the actual selected response before
stdout. Four focused tests pass, including a compact valid projection whose
pretty response exceeds the output limit. The actual public CLI driver is staged;
its process comparisons remain pending at this checkpoint. No API or launcher
route is wired, and existing native-current observations remain insufficient.

## Public invocation proof checkpoint

Signed implementation `3160095f` passes 36 actual unchanged CLI comparisons
(18 JSON and 18 text), 12 reference-matched malformed invocations, one adapter-only
empty invocation refusal, 20 unavailable/binding/privacy/quota controls, raw UTF-8
and broken stdout refusal. Native generated state is unchanged. Four source tests
and strict Core all-target Clippy pass. A dedicated Linux workflow binds the exact
source, host, participant/request/source digests, counts and false authority flags.
The next proof adds an actual reference-valid response that exceeds the native
whole-response cap; this refusal is deliberate and is not full-range parity.
No HTTP call, live capture, installed routing or new source authority is enabled.

The final actual run at `9b16808d12e7500811f16482392a2bc0ef90fae6` also
confirms one complete public reference preview that exceeds the native selected
response cap. Native refusal is exit 2 with empty stdout and unchanged generated
state. `evidence/2667/diagnostics-cli.json` records exact source, participant,
request and reference pins and all deliberate scope limits. The original binary
and process receipts are retained privately. Larger reference output, complete
live metadata, installed routing and other hosts remain unqualified.
