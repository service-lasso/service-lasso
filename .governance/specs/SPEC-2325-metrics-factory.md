# SPEC-2325 — New-root metrics provenance factory

Active Development; bounded prerequisite child #2325 of #2318, under #2316 / #2202.

- FACT-1: Expose runtime::metrics::KEY = service-metrics-v1 and
  fresh_metrics_document(&lasso_state::Workspace) -> anyhow::Result<Value>.
  Require snapshot generation0 AND empty documents. Return exactly
  {version:1,state:"pristine"}. The factory does not commit or mutate state.
- FACT-2: A trusted NEW-root creator can evaluate this factory and the Inbox
  factory before one atomic initial vector containing origin provenance and both
  markers. This module creates no state-to-Core dependency cycle and cannot infer
  pristine legacy history from a key name. Reject every nonzero generation,
  including empty document maps after prior writes/deletion.
- PROOF-1: Real generated private Workspaces prove factory nonmutation, composite
  atomic commit, durable reopen and prior-generation refusal. Run focused tests,
  Core clippy and existing Linux/Windows native Core CI, required checks and distinct
  review. Normally merge into develop and verify the exact integrated result before
  issue/board/worktree closure.

This marker contains no epoch, lifetime counters or initialized metrics. Discovery
and status do not initialize a producer. Full #2318 retains the ledger, source
metadata, lifecycle hooks, compatibility fence, actual effects/restart and closed
metrics projection. Metrics stays source-unavailable until that work is qualified.
No live workspace, release, deployment or broader metrics completion is authorized.
