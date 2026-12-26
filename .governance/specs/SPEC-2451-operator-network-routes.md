# Native operator network and routes (#2451)

Active under #2248 / SPEC-2202 R5–R7 and SPEC-2066 AP-1–AP-8.
Existing #2316, #2157 and #2267 retain their broader source/observed-fact gaps.

## Requirements

- NET1: Serve the closed operator v2 network rows from validated service endpoint
  declarations and current supervisor source. Preserve reference row identity,
  ordering, labels, protocol/port nulls, exposure/source and allocation availability.
  Never serialize raw URL credentials, command/environment bodies or local paths.
- NET2: Distinguish declared/configured intent from actual selected native port
  allocation. An allocation claim requires a currently running owned service and
  an unambiguous matching address in its retained native Config.ports. A narrow
  read-only getter may expose that internal address slice to the supervisor;
  no environment or filesystem identities leave it. Multiple endpoint identities
  and port names must not alias an ambiguous allocation. Do not infer listening
  or external reachability from a selected port or a running service.
- ROUTE1: Serve reference-compatible route rows from validated effective route
  metadata. Preserve provider/config-source/state/protocol/port/exposure and
  distinguish Traefik configuration intent from actual proxy health. Unsupported
  or unresolved source remains explicitly unavailable/unknown; do not invent an
  empty successful collection, public URL, live proxy or active route.
- PAGE1: Reuse #2449 Pages.page(q, || producer()) after that dependency lands.
  Producers return Option<Vec<Value>>; None means source_unavailable. Bound row
  counts, strings, per-page bytes and total snapshot bytes. At most 25 rows/page,
  frozen actor/role/route/epoch-bound traversal, no-store, strict query/cursor
  handling and peer-session refusal. No endpoint or row ID grants an effect.
- PROOF1: Compare actual unchanged TypeScript network/route builders and public
  projections for populated, empty, malformed/private and unsupported sources.
  Exercise genuine local native ownership/ports and independent scalar readback.
  Invoke unchanged Go and actual Rust Client.records readers on real HTTP, with
  multi-page traversal, session isolation, malformed/stale cursor, role and source
  denial, owner restart and no side effects from reads. Keep fixture/source,
  native-owner and supported-host claims separate.

## Ownership and delivery

Own rust/api/src/operator_network.rs, operator_routes.rs, focused tests and
rust/acceptance/operator-network.mjs. The approved narrow Core source getter lives
in a focused runtime module with minimal module wiring. Sequence shared dispatch
and cache integration with #2449; stage pending dependencies only in disposable
compositions. No security/MCP/Broker inventory scope (#2450/#2452), provider
resolver expansion, implicit host discovery, live workload, release or deployment.

Issue branch feature/2451-operator-network starts at develop
5668cd225725cb884e755beb0d41793b3624970b; isolated target /tmp/sl-2451-target.
Spec-first checkpoint makes no implementation or passing acceptance claim.

## Producer checkpoint

The isolated producers now match 26 calls to the actual unchanged TypeScript
network/route builder and public projection functions, including two-port inputs,
URL targets, automatic pending ports, public Traefik intent, unsupported transport,
mount/device metadata, health URL selectors and private/malformed URL inputs.
Three focused tests exercise identity-bound allocation, no allocation while
stopped, intent without proxy/liveness claims and malformed/private source refusal.
These are controlled-source projections. The approved Core getter compiles, but
real owned-port evidence, HTTP/shared-cache integration, actual client readers and
host qualification remain pending. Both producer files remain outside dispatch.

The native source proof now starts a real generated two-port service and reads
its retained owned address set. Both identities match their distinct selected
ports; missing owners yield no allocation. The generated sleep process opens
neither socket, demonstrated by independent successful binds, while its selected
allocation remains truthful. The projection adds no listening field and does not
rewrite the state file. Four focused producer/native-source tests pass. HTTP,
shared cache and actual client collection proofs remain pending.

## Disposable HTTP proof checkpoint

The issue producer head 844035a0 combined with pending #2449 7ab9cac0 and
two-file disposable dispatch wiring now passes actual HTTP proof: a generated
30-port native owner, stopped/running TypeScript reference rows, complete frozen
two-page traversal, no-store, strict invalid queries, anonymous refusal, Observer
read and cross-role cursor refusal, peer Admin session refusal, revoked session
refusal, and stale cursor refusal after owner restart. Reads preserve the recorded
process launch count. The generated process does not establish listener health.

The actual Rust Client.records Explorer probe is pinned to signed public TUI
de74c86cf9784d27cfc64a269b63fae579daf10f, binary SHA256
3ce1b6027e222586de6316cb79e38245ce8d716a44013ba51214a4d1215493cf.
Actual unchanged Go OperatorNetwork and OperatorRoutes each consume both pages
and validate the same 30 IDs and frozen source. Go internal/api remains identical
to reference 0c19a154d592e235d432271ffa4e1c1203ffefa6; the overlay receipt
is under _verification/rust-ga-2379/2451 and HTTP proof log is
/tmp/sl-2451-http-go-restart-proof.log. This is collection consumption, not UI or
effect adoption. Pure producers remain outside issue-branch dispatch until #2449
lands. CI integration, early-error no-store wrapper, final integrated review and normal
protected delivery remain outstanding. Broader public URL, listening/proxy health
and general resolver gaps stay in #2157/#2267.

A subsequent real HTTP run also proves unresolved network source returns 503
rather than an empty successful collection, while a genuinely empty catalog
returns two empty successful collections. Fresh snapshots after stop report no
allocation while the prior frozen traversal preserves its original allocation.
Evidence: /tmp/sl-2451-http-denials-proof.log. Common early-error no-store wiring
is coordinated with #2450 and remains an explicit pending check.

The #2450 common outer gateway no-store wrapper, staged only in the disposable
composition, passes the same complete fixture with explicit no-store assertions
on generated 200 and early 400/401/409/503 responses. Wrapper evidence is
/tmp/sl-2451-no-store-proof.log; its focused shared patch remains owned by the
coordinator, not adopted on this producer-only branch. Source SHA and patch
receipt: _verification/core2450/operator-no-store.patch. Final integrated shared
wiring and hosted qualification remain pending.

The replacement #2450 router middleware also passes a real oversized request
with Axum extractor413 and no-store, in addition to the complete 200/400/401/409/503
fixture and both actual clients. The prior handler-only wrapper did not cover
extractor errors; its evidence remains limited to exercised handler responses.
Current proof /tmp/sl-2451-middleware-proof.log uses middleware patch SHA256
8885b0e14146115facc64420b9c84ba05daab53ceee0349bb210847f4713caf0.
No malformed wire-protocol or every-parser rejection claim is made.

Strict standalone API all-target Clippy passes after two equivalent style fixes
(collapsed selector condition and eager constant Option fallback). The four
producer/native-owner tests and all26 actual TypeScript controlled-source cases
pass again. Logs /tmp/sl-2451-clippy-final.log, /tmp/sl-2451-lint-regression.log and
/tmp/sl-2451-projection-final.log. Prior first lint failure remains retained in
/tmp/sl-2451-clippy.log; no suppression or assertion change was used.

## Trusted UI fixture handoff

A qualification-only onRunning callback may receive the generated private origin,
Admin and Observer credentials after actual ownership and typed collection checks,
while the30+30-row source remains running. It receives no root path or command
body. The same controller still checks unchanged launch count, stops its owned
process and performs cursor/source/empty checks. The callback grants no API
capability and supplies no UI/effect/listener proof by itself. TUI #374 owns actual
keyboard80/120 consumption and its independent result. Runtime binaries are frozen
under _verification/rust-ga-2379/2451/5d652c80-binaries with exact hashes/limits.

## Signed consuming keyboard checkpoint

TUI #374 signed public source 6ffd9706fc24b89aa09b30abfdff3eb9a35aaae9
adds the actual collection_native.py keyboard proof, SHA256
b47330fbddb7390b832aec631d2b1f2ddfaf4889bb82f79de55a6edc78666103.
The immutable native TUI binary abb089f has SHA256
d2745118b3c74773b17df00afde569440746b657c1ff5d254ed6600940d0bedf.
Against the generated immutable Core5d source and trusted9e callback, Network and
Routes passed at80x24 and120x36 with restored PTYs and no mutation requests.
Each Core collection contains30 rows. Network displays31 including its existing
separate Host traffic row; Routes displays30. The controller still verifies
unchanged launch count and stop/restart/source/actor fences after the UI callback.
Evidence: _verification/tui374/logs/network-keyboard.log and hashed import-only
recipes in _verification/tui374/native-collections/network-recipes.json.
This invocation truthfully reports referenceCases0 and unchangedGoReadersfalse;
the26-case TypeScript and actual Go proofs above are separate retained runs.
The UI result proves metadata consumption, not listeners, proxy health, the
general resolver or lifecycle effects. Integrated transport and hosted CI remain
pending; this checkpoint does not qualify an integrated release candidate.


### N-RANGE: selected native allocation after #2507

For explicit ranged network endpoints, the observed row must use the exact
selected address retained by the same Runtime owner, in manifest network order.
Validate each observation against its declared bind and fixed/ranged bounds; do
not identify multiple endpoints by port alone or infer listening from allocation.
The preferred default remains declaration intent when stopped. A held preferred
port and a later preferred-now-free restart must prove actual selected Network
port/allocation and unchanged source declarations. Fleet has no address field;
do not invent an address or health claim in that projection. Preserve earlier
fixed-port, source-denial, frozen-page and no-store proofs. This newly identified
composition gap is open until the native ranged fixture passes.

N-RANGE implementation checkpoint: declaration-ordered native selection now
projects actual ranged ports after validating bind, fixed/range bounds and source
normalization. Unit proof rejects swapped endpoint identities, missing/foreign
choices and fixed-port movement. Existing five API projection tests pass at
/tmp/sl-2451-selected-unit.log. Isolated e976fb32 + #2440 composition proves
held preferred -> initial fallback -> live fallback -> preferred-now-free, actual
health, immutable generated bytes and selected Network allocation; Fleet contains
no address field (/tmp/sl-2440-range-live3.log and live5.log). Endpoint-dependent
render replacement is separately refused under #2515. This is native integration
evidence; no new HTTP/client/reference or hosted claim is made by this checkpoint.
