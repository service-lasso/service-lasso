# SPEC-2177 — Catalog-only ordinary npm distribution

Status: Active. Owner: Core #2177. Mode: Development.

The owner directs Core to acquire operator artifacts through its existing pinned
catalog/provider lifecycle. Ordinary npm and GitHub distributions carry provider
metadata, not bundled CLI/TUI archives. This replaces the ordinary distribution
portion of SPEC-2089; protected/scoped and historical receipts remain unchanged.

- AC-2177-1: Ordinary npm ships exactly the pinned `services/@cli/service.json`
  and `services/@tui/service.json` operator catalog entries, with no operator
  archives (including portable CLI), retained archive manifests or downloads at
  package staging. Required metadata must equal the source-owned catalog.
- AC-2177-2: A normal clean installed npm consumer automatically discovers the
  shipped providers in its default services root. Bootstrap is exclusive to the
  verifiable ordinary npm layout; source/SDK/custom roots, existing catalog
  entries and installed state remain unchanged. Never follow destination links.
- AC-2177-3: Plain installed client launch against a running Core uses existing
  verified release provider install/config; subsequent launch reuses installed
  state. Informational help/version retain existing preparation policy. No new
  downloader or change to provider checks, permissions, tokens or connections.
  For installed npm default roots containing exactly @cli/@tui, start/restart
  omit the starter baseline bootstrap; existing starter catalogs retain it.
  Operator providers do not autostart or download artifacts at Core startup.
- AC-2177-4: Before publication, inspect actual npm pack entries and measured
  compressed/unpacked sizes (maximum 20 MiB/80 MiB). Reject operator archives,
  missing/altered metadata and unexpected catalog payload. Prove fresh isolated
  pack/install, provider first launch and reuse, including native versions.
- AC-2177-5: Explicit scoped staging/verification retains its protected payload
  and qualification contract. Historical receipts remain independently readable.

## Related work

Core #2178 / SPEC-2178 AC-2178-1..3 owns ordinary GitHub archive catalog-only
packaging and acquired-consumer proofs. #2175 retains publication authority and
exact-candidate public verification; this task does not publish or declare GA.
