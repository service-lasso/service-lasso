# Native update policy, notifications and verified rollback (#2385)

Active Development under #2271, #2260, #2379 and SPEC-2202 R5–R7.
The coordinator approved this separate bounded snapshot blueprint before runtime work.

## Existing contracts

The supervisor owns immutable verified catalog receipts and atomically commits
active selections with lifecycle state. HTTP #2386 binds check/download/install;
MCP update operations share the same native release methods. Current installation
has no retained prior selection, bypasses updates.mode, refuses force/windows and
requires stopped services. Inbox v1 has no availability/download producer facts.
No new remote rollback route is introduced by this bounded follow-up.

## Requirements

- UP1: Emit real available/downloaded/installed/failed Inbox facts from the shared
  native release owner. Preflight notification capacity before any release effect;
  a missing, corrupt or full Inbox refuses mutation. Persist successful release
  transitions and their notification in one workspace commit. Anonymous/observer
  denial must still produce no service/release effect.
- UP2: Retain the verified previous catalog selection on install. Use a separate
  closed `service-release-snapshots-v1` workspace document containing only manifest
  identity, tag/digest candidate identities and a verified receipt-content
  commitment (archive digest/size and relative-file digest inventory). Do not rewrite the existing release
  or Inbox schemas, expose host paths, infer a snapshot from a success flag, or
  fetch anything while assessing rollback. Preserve old documents and refuse stale,
  missing or corrupt snapshot/receipt evidence.
- UP3: Prove transactional replacement by retaining immutable previous bytes,
  verifying the previous and candidate receipt before selection commit, and
  providing a trusted supervisor-only restore method. Restore requires current
  generation, unchanged declarations, stopped custody and verified prior bytes;
  it atomically switches selection and remains recoverable after restart. No
  caller-controlled path, URL or executable is accepted.
- UP4: Enforce reference install mode and install-window deferral. Explicitly
  confirmed force may override mode/window but never integrity, owner custody,
  confirmation or rollback-evidence requirements. Keep clock/timezone handling
  explicit and deterministic. Preserve safe refusal for unsupported hook or
  lifecycle-policy combinations until their orchestration authority is approved.
- UP5: Return truthful rollback readiness and actual running/forced observations
  through HTTP and MCP, with no synthetic ready result or hidden policy bypass.
  Preserve existing role, confirmation, preview/replay and candidate binding.

## Proposed implementation and authority boundaries

A small separate snapshot document avoids adding fields rejected by the existing
strict release decoder. Immutable cache receipt verification supplies the snapshot;
restoration changes catalog selection rather than copying files into live roots.
The old owner can ignore the new document without losing original release fields.
A new native Inbox capacity preflight and two closed fact variants use the existing
v1 item vocabulary, retaining schema/read compatibility.

The snapshot document is bounded to 256 services. Current and previous endpoints
include a baseline-selection discriminator so an originally unpinned manifest
receipt can be verified at its actual immutable cache identity without fetching.
Both current release selection and installed digest must match before restore.
Managed stop/start of dependent services and arbitrary update hooks are separate
orchestration boundaries: this proposal does not grant an Updates actor new
lifecycle targets or command execution. Force is limited to authorized mode/window override. A live process, retry or
active desired state remains a refusal; force never switches a live pointer.

## Proof

Use fresh, explicitly initialized Inbox workspaces and generated verified local
catalog receipts; bind runs to the exact candidate. Exercise capacity/missing-source
refusal, available/download notification readback and deduplication, policy/force
confirmation denials, stopped install, digest corruption before download/install,
prior snapshot integrity, restore and restart. Differential policy checks use the
actual reference behavior. Compose #2386 only in disposable proof work until it
lands; repeat the integrated proof before closure. Record unsupported policy cases
and keep full #2385 qualification open if any required contract remains unverified.

Managed lifecycle/hook and live-force orchestration remains tracked in #2395.

### Verified source and generated-local evidence

The Core suite passes 71 tests (2 existing external-evidence tests ignored),
including eight scoped policy/snapshot tests and actual child interruption at
CandidateSynced, JournalSynced and Published. Strict Core/API Clippy and all 23
API tests pass. The actual reference action function matches nine mode/force,
IANA overnight and equal-time boundary cases; these intentionally stop at
rollback-readiness refusal without attempting acquisition.

The real HTTP and MCP SDK journeys pass, including force-bound confirmation and
replay. The HTTP fixture uses only generated verified local receipts and checks
actual persisted availability/download/install/failure Inbox facts. The exact
prior gateway efcb2d46cd1350e2a6f922be3321a60fb5629375 opens restored state,
reinstalls v2, then the current owner refuses the resulting stale snapshot without
a state write. Linux CI builds that pinned prior gateway in a separate target.

Failed fixture observations are retained under owned `/tmp/lasso-update-http-*`
roots: stale expected failure count, an initializer argument-count assertion, and
an assertion against nonexistent `update.installed` response data. These were
test defects corrected before passing reruns; all child listeners were reaped.
No hosted acquisition, Windows backend or managed orchestration claim follows.
MCP retains its existing closed response schema and shared enforcement; the full
five-check readiness report is exposed only by HTTP in this bounded slice.
