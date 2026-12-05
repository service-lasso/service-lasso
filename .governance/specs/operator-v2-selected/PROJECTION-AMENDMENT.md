# Real read projections — Core #2065

Development, active. Governing approved scope: docs/development/operator-v2-parity-plan.md Phase 1.

AC-P2065-1: Graph projects dependency→dependent edges and missing nodes, bounded groups and revision-bound pages. Variables expose only name/scope/resolution (set/unset/masked), never values. Endpoints expose protocol/port and actual current-generation availability.
AC-P2065-2: Health transitions and lifecycle/setup/action/update history use existing durable sources, newest first and filtered. Inbox/queue/audit project only closed metadata; visible/open defaults and service counts derive from those stores. Audit requires general read and audit read.
AC-P2065-3: Metadata GET reads durable preferences with its own revision; PATCH validates expectedRevision and partial favorite/position fields under the shared metadata writer lock, including legacy writes. Stale CAS fails 409; missing defaults differ from present files, corruption is unavailable rather than false.
AC-P2065-4: Real Core HTTP tests exercise all routes, filters, paging, secret omission, denied reads and metadata races/restart. Included in test:v2 and hosted v2-product-e2e. Coverage docs distinguish fixture evidence from native release qualification.

The approved plan deliberately selects set/unset/masked over the older TUI validator's configured/resolved/unresolved/unavailable enum. Phase 4 owns client decoder synchronization. Current TUI sends history kind=; accept both kind and the plan's filter= aliases. Global store rows without a service use the valid reserved service identity @runtime; no invented service ownership.

Distinct review reconciliation: snapshots bind the actual workspace, services root, runtime instance and generation as well as principal/query. Optional unread/pending source failures yield null counts without disabling service browsing; explicit feeds still fail closed. V1 coordinate normalization stays compatible, while v2 only admits integer coordinates in ±100000 and returns typed source errors for unrepresentable legacy records. GET, CAS and its returned readback share the same cross-process metadata writer lock. Discovery uses the existing lifecycle journey for history, and service_meta_read/service_meta_patch capabilities for metadata; new unknown history/meta/removal journey enum values are not introduced.
