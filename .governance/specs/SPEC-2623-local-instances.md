# Development - #2623 Local instance metadata

## P1 - Pure classified-record projection

Reproduce src/server/operator-v2-instances.ts projectLocalInstances for bounded
classified records and actual Rust TUI Explorer Instances DTOs. Emit only id,
constant name, status, canonical loopback baseUrl and normalized lastSeen. Never
emit paths, tokens, generation/process identifiers, command arguments or input
extras. This does not select a connection or establish a registry authority.

Filter invalid sl_ plus sixteen lowercase hex IDs, group/sort IDs, prefer active
records, choose the greatest startedAt by JS UTF-16 lexical order with first-tie
retention, and make duplicate-active groups unknown with no endpoint. Match
WHATWG http/https loopback origin and numeric port; reject credential-bearing
origins and drop path/query/fragment rather than expose them. Do not make requests.

Bound input/frame, count and fields before expensive parsing. Support canonical
writer ISO timestamps and explicit invalid-heartbeat null cases; unqualified
legacy date grammar, over-limit or malformed classified facts fail unavailable
rather than fabricate lastSeen/status or claim complete registry-reader parity.
Keep the module dormant through an example-private compile path until facade
integration is coordinated. Compare independent unchanged TS projection, positive,
empty, duplicate, malformed/foreign URL, port and heartbeat cases; actual TUI
consumption remains a separate required HTTP proof.

## P2 - Existing canonical host registry reader

Read only the existing canonical host registry defined by runtime/instance/registry.ts
readRuntimeInstanceRegistry. No writer, alternate persisted path, new ID derivation,
query-selected file, ambient runtime override or implicit connection selection.
Use held regular files and verified original path/owner identity with bounded
reads and final rechecks. Distinguish genuine absent registry from malformed,
foreign, aliased or unsupported source; unavailable is not an invented empty list.

Match normalizeRegistry and classifyRecord, including existing workspace process
ownership, generation/instance binding, process identity/presence and lease expiry.
Stored active status alone is insufficient. PID observation grants no process
adoption/control. A current-workspace NativeInstance is not a global registry.
Flag any missing captured home/source capability or unimplemented platform/legacy
reader before activation; keep unsupported paths unavailable and land independent
projection work without inferring authority.

## P3 - Local-only paged route and real clients

Coordinate shared gateway/lib wiring with the integration owner. GET operator-v2
instances uses existing authorization, Host/Origin/local-only checks and no-store
middleware before cached paging; preserve actor/role/route/epoch cursor binding,
limits and frozen-snapshot behavior. No tokens, paths or connection effects.
Prove real Rust TUI and independent reference/native HTTP positive, empty,
malformed, foreign, duplicate, paging and unavailable cases with immutable source
and binary identities, generated-state unchanged and failure roots preserved.
Do not close the issue or claim installed/reader admission from pure examples.

### P3-A - Qualification-only typed consumer preparation

Build a Core-authored instance-only example against immutable TUI SDK revision
2371b31bb989bb1b3e4e025c4ebd84c95bb87429 in a private extracted source tree.
Use only explicit generated loopback origin and Admin-token child environment,
call existing connect and records(Collection::Instances), and emit public typed
metadata with projectionOnly=true/effectsVerified=false. Do not modify the public
TUI probe, infer selection, use ambient connection defaults, or credit a build as
actual HTTP/native registry qualification. Preserve source/binary pins for the
later P3 route proof. Production and generated source capabilities stay separate.

### P1-CI - Independent generated projection gate

Use a dedicated Linux job for locked API example tests, strict example lint and
the existing 44 canonical TypeScript comparisons, positive row cap, six explicit
safety differences and six malformed frames. Build the canonical reference from
an exact checkout archive in a private external directory; npm uses umask 022
only in its subshell. Keep Cargo output outside the checkout, preserve clean
source checks, and upload the bounded JSON receipt with missing files treated as
a failure. This gate proves generated pure projection only, not a host registry
reader, native route, installed TUI or selection. Keep the issue open.

### P2-A - Dormant terminal-record normalization

Before held filesystem integration, accept a bounded supplied raw registry only
in an isolated qualification example. Match canonical required-field filtering,
heartbeat fallback and terminal phase/stopped classification; terminal records
need no workspace/process inspection. Refuse the entire projection if any valid
nonterminal record needs unavailable ownership observations. Never trust stored
active status, infer unknown, follow registry workspace paths, or read account
home in this example. Compare against the unchanged canonical registry reader
using a private explicit generated reference file; the reference-only existing
path override is not a native runtime input. Keep readerAuthority=false and all
production/global-reader/HTTP/selection claims false. Missing or unsupported
formats and finite limits remain explicit. This is not live host source capture.

### P2-B - Generated-only held source fixture

Do not capture OS account home or live workspace/process/host authority. An
explicit Linux qualification example accepts only --generated-fixture followed
by an absolute existing canonical directory. Require current-UID-owned 0700
root and .service-lasso directories, exact 0600 single-link marker
.generated-instance-registry containing service-lasso-instance-registry-fixture.v1
plus newline, and exact 0600 single-link regular .service-lasso/instances.json.
The fixture document must be an object with version 1 and an instances array;
other document versions/shapes remain unavailable even though the pure metadata
normalizer can project an empty result from absent fields. Only the fixed inventory
is admitted; missing source, backup-only source, unknown
member, symlink, special file, alias, mode/owner drift and unknown arguments
refuse without stdout or mutation. Open members relative to retained directory
handles with no-follow/nonblocking flags. Bound source to 4 MiB before parsing,
retain bounded exact bytes and metadata identity, and recheck held plus named
directories/members/inventory after reading and immediately before output. Feed
only the existing terminal normalizer and public projector; nonterminal state
remains unavailable, no record path is opened. Serialize the full bounded wrapper
before any output and never echo input/errors/paths.

Prove positive empty/terminal metadata against the unchanged reference and
negative missing marker/source, malformed/oversized JSON, nonterminal state,
alias/special file/hardlink, modes and substitution under an explicit controlled
observation seam. Preserve all failed fixture roots and source/binary identities.
No production export, runtime override, reader selection, other-OS or installed
qualification. Held descriptors and repeated identity checks protect this private
generated source under cooperative ownership; they do not establish exclusion
against an adversarial same-UID process. Keep the entire live host-reader scope
held pending the architect decision.
