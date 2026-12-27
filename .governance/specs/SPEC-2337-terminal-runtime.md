# Supervised private terminal lifecycle (#2337)

Active Development under #2268 and SPEC-2202 R3/R5, dependent on #2329.

- Admit only a closed enabled declaration with bounded rows and columns
  on Linux. Require process-only readiness. Reject incompatible policies
  before launching dependencies. Preserve ordinary non-terminal services.
- Keep the sole PTY custodian in the existing Running entry. The supervisor
  uses the same lifecycle persistence, lease, failure and shutdown path.
  No raw screen data in status, logs, audit or persisted state. Require
  the owning runtime, current live service and matching launch generation
  for every private read, input and resize, including after owner restart.
  Do not add a remote input or screen endpoint in this workstream.
- Test real PTY behavior, invalid declarations, stale handles, normal logs,
  stop, restart, owner loss and repeated catalog-selected Echo TUI launch
  with its own persistent data. Prove ordinary process and cross-host
  behavior. Preserve protected workspace, metrics and admission checks.
  No release, user workspace or default change.
