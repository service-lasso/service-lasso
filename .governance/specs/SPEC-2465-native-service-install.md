# Development · #2465 · Canonical native service install adapter

## I1 · Canonical command and authority

Implement `service-lasso install <serviceId> [--services-root <path>]
[--workspace-root <path>] [--json]` as an adapter to the established native
service-install owner. Preserve the unchanged TypeScript parser's admitted
argument forms, missing/extra/unknown-option failures and root precedence through
actual paired executable tests. Resolve all arguments and authority before any
workspace, catalog, acquisition or configuration writes. No Node fallback, second
installer, implicit baseline bootstrap or production catalog/default transition.

Begin with an existing authenticated native owner and a stopped target. A
stopped workspace must enter that same checked owner with all required linked
journals admitted under its lease before effects. No authless Runtime fallback,
PID adoption, manufactured browser identity or alternate credential authority.
Preserve role, actor, revision, preview/confirmation, replay and uncertainty
boundaries of the existing owner. Startup and adapter integration depend on
#2383 foundation; existing catalog acquisition and API install semantics remain
owned by their established implementations. Operator catalog registration/install
is distinct from service artifact installation and cannot substitute for it.

## I2 · Effects and compatibility

Install without starting the target or dependencies. Preserve existing configured
data, durable autostart/desired policy and unrelated owners. Admit dependencies
through the established owner in the exact supported order; do not silently
launch them to satisfy install. Reuse pinned host/version/archive and extracted
payload admission and verified offline cache reuse. Failed acquisition,
extraction or materialization preserves revalidated prior installation and
configuration, with uncertainty retained where rollback cannot be proved.

The reference command also accepts services without an artifact and materializes
manifest-owned install files. Current Core `can_install` requires a resolvable
artifact. Treat this as an explicit owner-contract gap until a reviewed backend
path and actual reference proof cover it; do not pretend a no-op installed receipt
is parity. Reference behavior for an already managed live target also needs an
explicit supported/refused classification rather than inferred process effects.

## I3 · Result projection

Reference `installServiceFromCli` returns LifecycleActionResponse plus resolved
`servicesRoot` and `workspaceRoot`; JSON includes action, serviceId, ok, message,
state, statePaths and roots. Text reports service, roots, installed/running and
admitted artifact paths. Current Core install returns a smaller receipt
(serviceId, digest, reused, size, installed/configured/running). Obtain missing
fields from an authoritative owner projection; do not invent reference state,
paths, timestamps, ownership or success from archive acquisition alone. Keep a
field-by-field matrix and disclose uncovered fields before admission. Credentials,
private payloads and unreviewed source errors must not reach stdout/stderr.

## I4 · Proof

Pin the unchanged TypeScript source and actual executable reference. Compare
cold, configured, warm and offline installation, dependency behavior, exact output
and real state/process effects. Exercise missing/unknown IDs, malformed/duplicate
flags, root/environment precedence, foreign leases/live owner, stale revision,
permission denial, changed manifest/archive/payload, failed extraction and failed
configuration. Assert prior bytes and owners remain unchanged on refusal.

Run native operation with Node/Go absent from PATH through the exact installed
archive entrypoint, retain immutable source/archive/payload pins and distinguish
source, generated fixtures and hosted physical-host evidence. Verify applicable
host lanes. No default/install adoption claim before exact owner and adapter
contracts, distinct review, required checks and postmerge proof are complete.

## I5 · Delivery and current stage

This issue is initially spec and compatibility mapping only. Product flags/help
remain unchanged until the corresponding command, output and effect slice is
qualified. Keep incomplete receipt fields and native owner prerequisites explicit;
normal issue-scoped delivery targets develop with signed pushes, independent
exact-head review, required checks, merge, postmerge proof and clean worktree
closure. This spec grants no release, publication, deployment or migration.

## I6 · Proposed writer/reader semantics (review pending)

Retain lifecycle-v1 as installation authority; never write compatibility .state
mirrors merely to reproduce output paths. Proposed typed optional install receipt
and pending fence is absent for untouched old workspaces and present before the
first additional install-file write. Earlier strict Saved readers must refuse a
workspace containing it. Current owner validates all receipt members, stage
identities, physical roots and declared file hashes before any reconciliation.
This requires updating the explicit minimum-reader contract and its actual prior
reader proof; partial reader inspection cannot admit it.

Split install declarations from configuration declarations. Initial install may
prepare only install outputs under existing private native run custody and must
not create config outputs or mark data_paths/configured. Reinstall may replace
only previously recorded exact install outputs after verified preimages, while
preserving configuration, user data, desired roots and unrelated owners. Commit
receipt and artifact selection only after all named outputs verify. An uncertain
interrupted transition remains fenced and refuses startup before reconciliation;
never overwrite or delete unknown bytes. Failure compensation must prove exact
preimages and named identity before restoring files. Additional transaction and
statePaths projection semantics require coordinator review before implementation.


Preparation isolates the existing can_install/install implementation in
runtime/install.rs without changing its artifact-only admission, effects, receipt
or persistence. I6 and output authority remain held for the owner decision; no
additional install fields, file effects or command flags are admitted by this
refactor. Existing callers retain the same owner method.
