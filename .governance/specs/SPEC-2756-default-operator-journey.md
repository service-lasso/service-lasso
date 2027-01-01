# SPEC-2756 · Default operator and native workspace journey

## D1 · User-visible outcome

Normal default CLI and attached TUI acquisition and native Core startup must
work in either order, including restart and offline cache reuse, under the same
selected workspace. This is the #2756 behavior, not merely a refusal to create a
conflicting legacy cache. Preserve workspace and service-data identity, every
existing cache byte, explicit selection and fresh-binding precedence, and
separate-root journeys. Do not silently move, delete, overwrite, recover,
relabel or adopt existing user data, weaken native isolation, or infer authority
from a cache name or receipt.

## D2 · Fresh and existing inputs

For a genuinely new default workspace, define one coordinated first-use layout
that both native and operator paths can create or discover regardless of which
arrives first. Existing native roots without an operator cache, existing valid
historical operator caches, explicit fresh bindings, unrelated entries,
incomplete roots and redirected/tampered inputs need distinct reviewed outcomes.
An existing valid historical cache remains at its original location; no existing
root or cache may be migrated or adopted implicitly. Any new binding, sidecar
or cache placement requires proof that it neither reinterprets existing data
nor weakens physical ownership, no-follow, image and execution custody. Unknown
or uncertain states refuse before mutation.

Draft #2772 explicit fresh initialization is a candidate input, not proof of the
default journey: it currently initializes only an absent workspace under a
private parent, is Linux-specific, requires an explicit command, and does not
solve stopped unbound or existing historical layouts. Preserve that branch and
its original Windows and dispatcher-skew limitations.

## D3 · Admission and publication

The #2804 shared-claim, read-only classification, root identity, absent/empty
semantics, staging interruption and owner handoff requirements apply to every
participating path. Both native launcher and direct gateway must be accounted
for, as must first client acquisition. A proposed atomic staged publication is
not product authority until canonical root-bound construction, private staging
and orphan disposition, no-replace/physical custody, crash behavior, host
support and launcher-to-gateway handoff have distinct architectural review and
native evidence. Unsupported or unproven host behavior refuses without an
unlocked fallback. Nonparticipating old dispatchers remain outside a new
cooperative guarantee; preserve the observed skew and do not claim rollback.

## D4 · Required end-to-end proof

Use actual exact-source installed Rust CLI and attached-terminal TUI, pinned
catalog archives and extracted images, native Core, REST and MCP on applicable
Linux and Windows x64/ARM64 hosts. Exercise client-first and runtime-first,
new and valid existing inputs, stopped/live restart, cache reuse, rejected
tampering, unrelated entries, identity changes and forced first-use races.
Prove resulting workspace/service identity and preserved data before/after;
record host/artifact provenance and separate unavailable observations. Existing
#2554/#2561/#2563 routes and all prior failures remain distinct. Unit or
synthetic controls do not substitute for this installed journey. No release,
publication, deployment or promotion authority follows.

## D5 · Current implementation gate

Before user-facing admission or default-journey wiring, a concrete design must resolve supported input
classification, native/client winner protocol, root-bound canonical layout,
existing-cache and new-cache custody, interruption/orphan disposition,
cross-host/cross-session behavior and launcher/direct-gateway handoff, with
distinct architecture review. Work may continue on reviewed test-only
prerequisites without claiming default journey completion.


## D6 · Unwired read-only native-marker observation

A separately reviewed state-crate prerequisite may expose a read-only,
non-authoritative observation of the existing native-marker refusal baseline.
Use existing owner-validated no-follow root traversal, reject unavailable or
zero identity, bind held/named root and ordinary namespace identities before
and after fixed marker-presence checks, and return unavailable on errors or
changes. Marker contents are not parsed; no lock, file, cache, recovery or
cleanup is created. A negative observation does not establish legacy validity,
exclude concurrent changes, authorize mutation, or replace the #2804 shared
claim. It must have no product admission caller until D3/D5 are satisfied.
Generated no-write tests and real per-host semantics remain required; exact API,
implementation and evidence receive distinct review before delivery.

## D7 · Candidate sibling operator storage

A new operator cache may be provisioned as a private sibling outside the
reserved native workspace, physically bound to the selected workspace without
changing the workspace path or native identity. This is a candidate, not
permission to move, import, overwrite or reinterpret an existing cache. An
existing explicit fresh binding retains precedence. A valid historical in-root
cache remains at its original location and needs a separately reviewed
coexistence outcome; unknown, redirected, invalid, partial or unrelated entries
inside the selected workspace or reserved cache/binding namespace refuse without
mutation rather than being adopted or cleaned. Ordinary project files elsewhere
in the workspace's parent are not classified as workspace contents and must not
by themselves prevent the default journey; mutable-parent custody remains a
separate unresolved proof obligation.

The design must support ordinary default working directories without changing
parent permissions or granting additional authority. Where the parent is not
private, specify and prove the new sibling's initial private security, held and
named parent/root/cache identities, binding anchored in trusted workspace
state, and refusal when another principal replaces or redirects a name. A
private child alone does not prove custody of a mutable parent. Handle absence,
existing native root without cache, client-first and native-first races,
interrupted publication, duplicate/conflicting bindings, and launcher/direct
gateway handoff under the reviewed #2804 protocol. Do not treat an unproven
cross-session lock or incomplete stage as success. Exact location, binding,
platform semantics and historical/nonempty-root handling require independent
architecture review before user-facing wiring or publication.
