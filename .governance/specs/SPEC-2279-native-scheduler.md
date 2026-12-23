# SPEC-2279 · Declared native calendar scheduling

Active · Development · #2279 · parents #2202 / #2207 · SPEC-2202 R5

## CAL-1 · Calendar and identity

Extend the opt-in native workflow engine to five-field cron (minute, hour,
day of month, month, day of week), including supported ranges, lists, steps,
names and calendar extensions, with an embedded IANA timezone database.
Reject malformed fields, unknown zones, seconds/year fields and macros explicitly.
The reviewed parser is `croner`; the timezone implementation is `chrono-tz`.
Day-of-month/day-of-week follow the parser's default Vixie OR semantics.
Bound expressions to 128 bytes, each next-occurrence search to eight calendar
years and 2,881 wall candidates, and retained occurrences to existing limits.
Dates outside the reviewed parser year range fail visibly. Scheduling
uses caller-supplied UTC milliseconds; it never consults host local time.

Each admitted slot is a valid absolute UTC occurrence. For a nonexistent local
wall time, skip it. For a repeated wall time, use its earlier UTC occurrence
once. Reopening must not reissue the later duplicate. A backwards clock never
replays accepted slots; forward jumps remain bounded to one native effect and
bounded occurrence creation per tick. Retain deterministic family/UTC-slot keys.
Existing Once/Interval and legacy serial catch-up submissions remain compatible.
The old rejection of valid nonuniform minute cron is superseded; replace that
specific assertion with positive calendar evidence, retaining malformed denials.

## POL-1 · Explicit declaration policy

Add an explicit policy-aware submission interface. It remains separate from
legacy submission so historical ledger identity/fingerprints are not silently
changed. Policy-aware admission upgrades the private ledger to schema version 2
only when that admission succeeds. The new reader supports v1/v2; v1 may not
contain policy/retry or disabled-family state. V2 disable tombstones must refer to
a consistent known family with disable policy, a recorded failure and no active
occurrences; duplicate/unknown/inconsistent references fail closed. An older v1-only reader must refuse v2 before effects.
No downgrade, stripping of deadlines or automatic rewrite into v1 is authorized.
Rollback reconciliation and prior-version compatibility are tracked by #2287.
Gateway admission selects policy only from the validated manifest
schedule and never from arbitrary client execution inputs.

`skip-if-running` records a due overlapping occurrence as skipped, without its
effects, when the same service/action already has an active run. `allow-parallel`
permits multiple active workflows with cooperative fair task progress; actual
native leaf effects remain serialized under the single workspace owner. It does
not claim simultaneous executor calls or detached process authority.

`record` retains the definite failure and advances the schedule. `disable-schedule`
retains failure and durably disables that family, including queued successors.
Cancellation remains distinct, durable and effective across every queued family
occurrence. No implicit adoption or activation of discovered schedules occurs.

## POL-2 · Definite, opted-in retries

`retry` permits at most three total attempts per task, spaced by at least one
minute of injected UTC time. Both the reviewed action's explicit `retrySafe: true`
and the native executor's definite/retry-safe failure attestation are required.
The trait defaults to denial. Authorization failure and uncertain effects are
never retried. Successful sibling effects are not replayed; dependent success
steps and always-cleanup retain their original semantics. Persist attempt count,
retry deadline and in-flight claim before each effect. Restart after an uncertain
claim remains failed for operator reconciliation even if retry was selected.
These are explicit native choices because the TypeScript registry forwards the
failure policy but does not implement its runtime semantics.

## INT-1 · Authenticated gateway integration

Sequence integration after #2251 lands. Preserve its authenticated owner binding,
current manifest revalidation, explicit confirmation, idempotent declaration
admission, cancellation, fixed native capabilities and private projections.
Expose only engine behavior with proved contracts. Dagu/handler/command execution
and broader response parity remain separately tracked; do not claim they work
because a cron declaration parses.

### INT-1A · Canonical declaration admission

The engine prerequisite landed in #2296 (`2a097556`) and the authenticated
baseline in #2281 (`72d28e38`). Integrate calendar/policy admission on that
canonical gateway, without replacing its guarded, metadata or configuration
routes. Policy comes only from the selected validated manifest declaration;
unknown enums, malformed types, zones and expressions remain denied before
admission. Retain default policy and exact v1 family identity/ledger bytes when
replaying an unchanged legacy declaration. New policy-aware families use the
existing version-2 fence; do not silently strip policy for old readers.

The gateway retry attestation is narrower than the engine: only the definite
pre-dispatch `action_state_rejected` refusal can qualify, and only with the
action's explicit boolean retrySafe opt-in. Never retry authorization refusal,
post-dispatch failure or ambiguous effects. Keep command, handler, payloadRef
and Dagu execution explicitly unsupported in this slice.

Generated real gateway proofs cover timezone/list admission, native effects,
API-worker recovery, declaration and credential revocation, retry/disable recovery
and v1 family replay. Credential rotation must hide old families, refuse their
cancellation/dispatch and still admit a new-owner manual effect. Controlled-clock DST/overlap/crash evidence remains engine
proof, separate from real wall-clock gateway recurrence. Controllers accept
absolute binary directories, bound preparation/startup/owned shutdown, report
the retained directory before fallible cleanup, and fail on forced or
unconfirmed shutdown. A narrow event observer may extend the existing HTTP
fixture helper without changing default readiness/custody semantics; restart
faults use only the current owned gateway's live worker event, never persisted
PIDs. Keep preparation/startup/forced-close refusal evidence and all original
positive assertions. Integrate the calendar suite into default native
acceptance and Linux/Windows gateway CI with the existing state-bin build. The
process-local receipt validator must recognize all thirteen required calendar
cases and require an explicit unsupported disposition. Actual partial receipts
remain unqualified with counted blockers; missing cases/dispositions or malformed
receipts fail closed, never become invalid merely because the suite was omitted
from the registry. Bind a regression to the actual generated calendar receipt.

## PROOF-1 · Automated native evidence

Native no-Node tests must produce real isolated filesystem effects across
calendar occurrences, irregular steps, leap dates, lists/ranges/names, timezone
conversion, DST gap/overlap, forward/backward clock changes, policy overlap,
record/disable/retry exhaustion, definite-failure opt-in denial, cancellation,
capacity and crash/reopen. Keep protected existing crash/storage/authorization
proofs. Extend the generated-fixture gateway proof to declared calendar admission
and policy denials/recovery with actual supervised effects; distinguish controlled
clock library proof from real wall-clock gateway proof. Run Linux/Windows CI and
the native acceptance controller. No live state, default switch, release or
publication is authorized.
