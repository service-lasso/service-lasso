# SPEC-2675-R · Installed HTTP reconciliation

Active Development; issue #2675. Reconcile the bounded `f3d07e55..a00252df`
HTTP harness onto current `develop`; preserve SPEC-2658 T1–T2 and SPEC-2685 S1–S2.

- HR1: One verified Linux x64 archive extraction runs exact discovery,
  configuration and diagnostics comparisons, current logs, resumed reads,
  stateless MCP reconnect and three capacity trials. Each continuity observation
  uses its own challenge. Keep the existing SDK, REST, stdio, viewer and binary
  identity checks; Broker event pages and other hosts remain outside scope.
- HR2: Admit exact observed fields and outcomes, refuse missing, changed,
  duplicate, wrongly typed or repeated-challenge evidence and preserve all
  34 SDK and 65 transport negative controls without inventing a passing receipt.
- HR3: Bring forward only required test-only driver dependencies absent from
  develop, reconcile their actual contracts, and preserve current #2685 complete
  task observation. Verify isolated fixtures using the pinned same-pair inputs
  and private process/network namespace; retain failures and do not release,
  deploy or touch live workspaces.

- HR4: Diagnostics bundle source and live endpoint are owned by #2540; its
  #2539 bounded projection prerequisite and a newly built verified Core archive
  must land before the complete #2675 suite can pass. Preserve this dependency
  and the observed 404; never replace it with synthetic or skipped evidence.
- HR5: Current-log HTTP integration is owned by #2480; the #2540 canonical
  bundle proof additionally depends on #2430 v2 Inbox rows. The provisional
  #2540 private integration observed current logs and restart counts, then a
  404 on the unavailable v2 Inbox listing. Retain both dependencies and do not
  present partial evidence as a completed installed HTTP proof.
- HR6: On the pinned verified same-pair archive, individual resume and MCP
  HTTP continuity cases passed, while each of three capacity trials observed
  data on request 129 before any of 128 partial connections was released.
  Current gateway source serves the listener without a connection admission
  limit. Preserve all three failures and their generated fixtures; the capacity
  contract requires independent owner-side resolution and a fresh verified
  archive. An early data event alone does not identify its HTTP status.
  The bounded listener is owned by #2501 / PR #2502; its reconciled candidate
  passed the existing generated capacity fixture locally. The original pinned
  archive failures remain authoritative until that work lands and a newly
  verified matching archive passes the installed proof.
- HR7: A separate unmerged, non-installed source combination exercised the
  configuration comparison, current logs, resume, MCP continuity and three
  capacity cases successfully. Its initial bundle case used a stale fixture
  binary and failed; after rebuilding the fixture from the combined source, the
  bundle case passed. The exact discovery comparison still lacked the MCP HTTP
  item owned by #2581. Retain both observations and binary identities; none is
  a substitute for the same-pair installed proof or its negative controls.
- HR8: A further generated Linux x64 source-only composition recorded all
  three HTTP comparisons and six distinct continuity cases, including three
  128-connection capacity challenges, as passing. Its source inputs and
  combined receipt are retained separately (input SHA-256
  `e874dcf0cf8987f9ca2756a05a4d908af2f8237f2511ab0fc0408b9ab10dd3dc`,
  receipt SHA-256 `5e9559b8189af5a7f6d742cee1411d8d059613bb29ac9edb2f1a9e22ae976965`).
  This unmerged composition is not an installed archive, does not replace the
  required same-pair negative controls, and does not qualify any host.
