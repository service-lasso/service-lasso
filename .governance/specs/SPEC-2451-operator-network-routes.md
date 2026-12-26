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
