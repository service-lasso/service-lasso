# Development · #2466 · Canonical native command adapters

## C1 · Exact command and effect map

The canonical TypeScript CLI is the reference, not similarly named API routes.
Keep parser/flags, JSON and text output, exit status, authority and actual effects
mapped per admitted increment. Native backend coverage alone does not admit a
launcher command. Service install is #2465; baseline start is #2454; lifecycle
foundation is #2383. Do not infer native readiness or default adoption from any
of these independently staged paths.

| Family | Canonical actions | Adapter boundary |
| --- | --- | --- |
| health | history [serviceId] | authoritative persisted health transitions; diagnostic health is different |
| doctor | status | existing runtime Doctor evidence; no recovery effect |
| readiness | gate | manifest/baseline/provider and optional Git diagnostics, never launch |
| lockfile | generate, verify | verify reads; generate uses established authorized writer |
| plan | start, stop, autostart, update-install, import | existing owner preview only |
| recovery | status, doctor, restart-preflight | existing recovery owner and exact read/preview scope |
| setup | list, run | list reads; run reuses bound setup owner |
| updates | list, check, download, install | explicit update owner, acquisition and activation separated |
| config-drift | report | actual configured inputs and owner state |
| config-apply | approved apply | existing revision/actor/confirmation and compensation owner |
| config-snapshot | existing snapshot actions | existing snapshot owner, exact caller selection |
| secrets | audit, rotation-readiness, provider-auth-required, rotate-plan, broker-backup, broker-restore | existing Broker/permission owner; private values never projected |
| backup | existing backup actions | existing backup owner, never unverified local mutation |
| diagnostics | bundle | explicit preview/apply boundary and bounded sanitized output |
| operator | existing operator actions | existing operation, deferred review and confirmation owner |
| services | import | existing catalog registration/admission and writer |
| template | check-upgrade | read-only comparison of discovered manifests |
| release | verify-manifest | read-only local manifest/assets validation; never publish |

Verify the exact subcommand set against src/cli.ts before each slice; broad family
names above do not grant new argument forms or permission. Help advertises only
qualified integrated commands. No Node fallback or production trust override.

## T1 · First pure projection: template check-upgrade

Port the existing buildTemplateUpgradeCompatibilityReport algorithm into a native
read-only projection over validated manifest snapshots. Preserve required and
optional execution-provider detection (including setup step providers), role and
artifact mismatches, source/release/version/platform findings, timestamp release
ordering, severity/locale ordering, status/counts and resolved root fields. Use
the existing native locale comparator. Do not acquire an artifact, initialize a
workspace, update a catalog or interpret compatibility as execution authority.

Prove exact JSON equality against the unchanged actual TypeScript projection,
then actual canonical CLI behavior for valid, missing, malformed and drifted
inventories. Bound decoded snapshots, reject malformed identities/shapes before
projection, keep source bytes unchanged and pin reference/native binaries. Pure
projection proof is preparation only: native discovery, parser/text/exit mapping,
installed launcher wiring and physical host qualification are separate gates.
No production command flags/help change until those gates pass distinct review.

## C2 · Runtime and mutation adapters

Runtime reads use the authenticated established owner with current source/session
and physical lane binding. Unavailable, stale or unsupported sources remain
explicit refusals; do not fill missing evidence with defaults. Preserve stopped
and live distinctions, private output limits and source integrity. Mutation
adapters reuse existing actor/revision/preview/confirmation/replay/uncertainty
owners and keep durable writer/reader contracts explicit. No authless fallback,
PID authority, inferred enrollment or new on-disk compatibility mirrors.

## C3 · Delivery and proof

Work from develop in isolated issue work; specs precede each admitted surface.
Use actual immutable references, generated fixtures, native executables and exact
installed archives with Node/Go absent from operation PATH. Assert real effects
or unchanged bytes as appropriate, not only receipt shape. Preserve failed and
unexecuted evidence separately, obtain exact independent review, complete required
checks and normal develop merge/postmerge/clean closure for each bounded slice.
The issue stays open until its full command/flag/effect map is qualified. No
release, publication, deployment, live migration or default transition authority.


T1 preparation includes a bounded pure Rust projection and a separate example
process. The paired driver pins the unchanged compiled template reference and
its timestamp comparator, checks exact serialized JSON (including omission and
ordering), and retains source/binary hashes. Coverage includes 104 actual
reference comparisons, missing/required/setup providers, compound drift, locale
ordering, JavaScript BOM/NEL trimming, Date.UTC overflow/year normalization and
seven malformed/bounded input refusals. This is pure projection evidence only;
no discovery, launcher parser/text output, installed command or host adoption is
admitted. The initial harness compared JavaScript undefined-valued object fields
before serialization; it now compares the actual JSON representation, where
those fields are omitted. Native output preserves reference insertion ordering.

The Linux/Windows native lifecycle workflow runs the paired pure projection
against the pinned unchanged TypeScript sources and locked compiler inputs.
Canonical source digests normalize checkout CRLF to LF; each host's exact built
JavaScript and native bytes remain separately recorded and unchanged throughout
the comparison. No cross-host byte identity is inferred from normalized source
pins. Hosted execution remains outstanding until actual checks finish.

Actual canonical reference/discovery preparation is a separate driver: discover
the repository's real manifests through the unchanged TypeScript reader, compare
the native pure projection with actual `template check-upgrade ... --json`, and
assert unchanged manifest bytes/identities and no workspace/config writes. This
uses reference discovery to prepare the native snapshot; it does not prove or
admit native discovery, parser integration, installed command or host execution.
The workflow retains this distinction in its receipt.

## T2 · Dormant template command adapter qualification

Compose reviewed T1 pure comparison and N3-D generated Linux read-only discovery
through a separate qualification executable. Stage canonical `template
check-upgrade` argument parsing and JSON/text formatting as a dormant module;
no production main/help route, live catalog, Runtime/Inventory, install, state
writer or default change. Keep qualification markers and all earlier native
metadata/filesystem safety refusals. This is not installed-command admission.

Compare actual unchanged TypeScript CLI invocations over the same generated core
and target catalogs: command/action/positional shape, supported relevant and
ignored global flags, duplicate/empty/option-looking values, unknown/stale input,
relative and explicit roots, exit status, JSON and text. Defaults follow the
canonical template action rather than unrelated runtime environment preferences.
Bind source, compiled CLI/native identities and all input files; require unchanged
file bytes/metadata and no workspace/config creation. Preserve explicit finite
native safety differences. Cross-host filesystem and actual installed routing
remain separate requirements before eventual production wiring.

T2's dormant parser retains option-looking values, duplicate last-wins core roots
and the template-only default independently of runtime roots. Its generated
Linux executable reuses N3-D's held reader and qualification marker; the refactor
retains the same reader bounds and revalidation. Pure text rendering explicitly
refuses control/bidi display text rather than reflecting it. This is a native
safety divergence, not a claim of complete canonical text admission.

The paired command proof covers 30 actual previous/native invocations, including
15 exact rendered outputs (two blocked reports with exit 1) and 15 parse/read
refusals. It binds canonical source/compiled/native hashes, Node version and the
clean exact native source revision; all generated input metadata and bytes are
unchanged. Linux CI consumes this path after the existing complete discovery
comparison. Other host execution and installed/main/help wiring remain open.

T2 generated filesystem composition refuses every ParentDir component before discovery. Canonical discovery opens the original spelling before report resolution, so lexical collapse could admit a nonexistent ancestor. Paired proof covers nonexistent/../target refusal; existing-directory and symlink-parent spellings accepted by the reference are explicit native safety refusals. No symlink/traversal admission is inferred from report path normalization.
