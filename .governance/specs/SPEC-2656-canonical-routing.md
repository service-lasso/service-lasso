# #2656 · Qualified canonical native launcher routing

Development. Owner cli110. Parent #2466 / #2383 / #2379. No release, deployment,
production/default transition or owner-held #2465/#2623 source/output adoption.

## C1 · Explicit dependency composition

Start the issue branch at current develop and preserve reviewed dependency heads
for launcher #2456 and aggregate #2620. Keep new routing as a separately reviewed
layer; do not bypass their normal eligible landing. After dependency squash,
merge actual develop normally and verify a clean issue-only delta. Build installed
qualification from an exact signed clean composition, retaining source/tree,
archive, extracted binary and component identities. Existing combined artifact
custody/lifetime hooks remain intact and are not replaced by a new trust model.

## C2 · Canonical release dispatch

Route `release verify-manifest` through the already qualified argv, normalization,
report, raw source and held asset readers. Preserve their closed generated marker,
owner/mode, no-follow, identity, byte/name/platform limits and declared safety
refusals. No arbitrary live source admission or new environment override. Retain
all source handles through complete bounded serialization, final verification and
stdout flush. Preserve canonical admitted JSON/text and exit 0/1; unsupported
input/source/host, invalid UTF-8 and output failure refuse statically with exit 2.
Never invoke Node/Go, a shell, a network resolver, operator client or legacy Runtime
as a fallback. Add no global initialization, workspace or catalog writes.

## C3 · Canonical template dispatch

Reuse qualified `template check-upgrade` grammar/rendering and marked source
normalization. Preserve its Linux-only admission and parent-traversal/alias/source
refusals; retain current and target source custody through output rather than
weakening the snapshot boundary. A later source change or unknown declaration
must refuse without partial output. Do not enable the dormant declaration backend
or infer full manifest/installed/default authority from accepted metadata.

## C4 · Launcher and custody ordering

Recognize only exact admitted command families before operator-client lookup and
runtime startup. Keep all existing cli/tui/runtime behavior and catalog-only
acquisition. In compositions with required ArtifactGuard, acquire the existing
guard before any new command and retain it through emission; malformed, missing,
retired or substituted profiles must refuse before source effects. Preserve the
existing informational/inspection exceptions without adding an escape. No help
claim for unimplemented or unqualified operations. Diagnostics/readiness routing
follows only under an existing closed observation capability; missing capability
is explicitly unavailable, never supplied assertions promoted to live authority.

## C5 · Actual installed proof and normal delivery

Use the existing exact native archive packaging/verification/install path in an
owned private generated fixture, with Node/Go absent from native operation PATH.
Compare the actual installed launcher against unchanged canonical reference JSON,
text and process exit. Cover marker omission, unmarked live-like roots, aliases,
wrong objects/modes/ownership, changed bytes/names/identity, quotas, unknown fields,
arguments/UTF-8 and broken output; assert no fallback, subprocess or state writes.
Keep failed roots, original process capabilities and all source/binary/archive
pins. Test required custody mode in the exact composed build and preserve client
and runtime smoke behavior. Relevant host qualification remains explicit. Require
distinct exact-head review, applicable green checks, normal develop PR landing,
postmerge results and recorded issue/worktree/evidence disposition. Parent #2466
stays open for missing sources, commands, installed/default and host requirements.

## Implementation checkpoint

The isolated dependency composition retains reviewed aggregate `8827a900` and launcher
`8384be6c`; only additive governance conflicts were resolved manually. The new Core
facade reuses the exact generated release reader/normalizer and retains both template
catalog captures through rendering, final verification and output flush. Launcher
dispatch precedes runtime/client lookup; readiness and diagnostics remain unavailable
without an admitted observation capability. Seven focused source/output tests pass.
This is not installed archive or required-custody composition qualification; those C5
proofs remain outstanding. Full offline metadata resolved all five affected consumers.

Actual process comparison identified and corrected template failure exit mapping:
canonical parse/source refusals return 1, output delivery/flush failures return 2.
Release keeps its qualified refusal exit 2. The existing release process driver
now has an explicit launcher mode with the launcher static error and recognized
release UTF-8 argv case; default example behavior is unchanged. Empty launcher
argv remains the existing runtime path, outside the release adapter contract.
