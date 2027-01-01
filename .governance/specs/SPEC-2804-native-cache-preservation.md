# Development · #2804 · Preserve native roots during first operator acquisition

## P1 · Selection and preservation
Before a new legacy operator cache is created, the launcher must establish whether the selected workspace is already a dedicated native lane, including a cleanly stopped lane. If so, refuse new legacy-cache creation without changing the workspace or existing service data. Do not delete, move, recover, adopt or reinterpret any existing object. Preserve valid existing historical offline caches, separately selected client roots, and explicit #2770 fresh bindings and their precedence. Informational commands retain their current non-creating behavior. This does not implement default same-root coexistence or repair an existing collision.

## P2 · Concurrent initialization
A native initialization and a first legacy-cache creation targeting the same absent or empty root must not both publish incompatible state. Any admission mechanism must establish exclusion or a race-free winning claim before mutation; a pathname existence check alone cannot prove that. If the client wins, native initialization may refuse without modifying the cache; if native custody wins, the client must refuse without creating the cache. Uncertain identity, overlap or concurrent ownership must fail closed without deletion or adoption. Do not relax the native workspace root check or introduce a new authority for existing state.

## P3 · Proof and sequencing
Require distinct architecture review before implementation. Exercise the actual CLI and TUI dispatcher against generated runtime-first and stopped native roots, absent and empty separate roots, historical valid offline caches and explicit fresh bindings where available; verify unsuccessful acquisition, exact retained state and clean native restart. Add controlled concurrent-initialization proof, negative and data-identity regressions. Sequence launcher integration with #2772; require applicable native hosts, normal protected review/checks and postmerge verification. No live roots, release, deployment or migration.

## P4 · Shared fresh-root arbitration prerequisite

The native owner, including direct gateway entry, and the legacy client must
participate in the same fresh-root claim or an independently proven equivalent
atomic single-winner primitive. A client-only lock or marker observation does
not serialize a native writer. Bind arbitration to the physical root identity;
for absent roots account for exclusive creation and for existing empty roots
prove the same identity through admission and release. An interrupted claimant
must leave no marker that a later owner silently adopts; any uncertain retained
state refuses without deletion or recovery. Do not introduce persistent extra
root entries. Prove native-first and client-first winners, a paused contender
and crash/interruption on each claimed native host. Any change outside launcher
selection requires explicit scope reconciliation before implementation. A
concrete protocol and its exact implementation require distinct architecture
review before code or trial.
