# Rust distribution integration and qualification

Active #2379. Extends SPEC-2202 and the existing operator and migration contracts.
The issue branches retain their own acceptance, reviews, checks and delivery.
Use this branch for cross-cutting changes and repeatable, isolated proofs. Record
the exact combined source before tests. Reconcile against the reviewed changes
on develop before submitting the residual integration delta. Preserve failed
proofs and never use this branch as a shortcut around an open delivery gate.

## I1 · Owner and transport
Compose the API worker, HTTP and stdio MCP with one native runtime. Enforce
authenticated roles, session identity, command binding, launch policy, fresh
Broker authority and admission of related journals before service recovery.
A read, replay or cleanup cannot confer fresh execution rights. Test stopped
and interrupted executions, protected setup, third-party Broker loss, stale
revisions, restart and cross-owner isolation. Cover #2300, #2321, #2333,
#2338, #2340, #2348, #2380–#2382, #2409–#2410, #2436, #2438, #2441,
#2449, #2461, #2464, #2468–#2469 and #2471–#2474.

## I2 · Operator and automation
Keep distinct command, setup, update, registration, catalog, removal, reload
and restore plans and preserve their ownership and cancellation semantics.
Verify state-backed metrics and inbox reads, terminal final capture, protected
metadata, service health, Admin sessions, migration handover, old-reader
refusal, SDK calls and actual clients. Track #2317–#2318, #2336–#2337,
#2339, #2344, #2347, #2402, #2411–#2417, #2422, #2425, #2429–#2431,
#2443, #2447–#2448 and #2450–#2452. Controller results must distinguish a
source rehearsal from a catalog install and generated data from live adoption.

## I3 · Distribution gate
Complete #2383, #2384, #2467 and corresponding CLI/TUI gates. Require
supported-platform builds and runs with matching artifact hashes, catalog
acquisition, verification, restart, reconnection and rollback, all without
Node or Go as product prerequisites. Keep reference tools and user-selected
managed runtimes separate from product dependencies. Require green, reviewed
postmerge results and an exact candidate. No automatic release, declaration
of GA, adoption of user data or mutation of the running installation.

## I4 · Automated provider and migration evidence
Run actual provider, selector, lockfile, readiness, inbox and protected Broker
consumption proofs as part of the full controller. Treat scoped evidence
as independent from the remaining host and provider qualification.

For #2287 require real reference HTTP service metadata mutation and readback
on an independent generated copy, plus identical native requests and response
bodies for favorite and graph position. Require malformed input refusal,
persisted metadata equality, restart, replay and unchanged exported bytes.
The protected native trial must continue to refuse unmapped lifecycle return.
A missing reference comparison, substituted binary or skipped refusal trial
must fail the aggregate. Preserve independent store, operator custody and
lifecycle translation blockers. No live migration.

## I4 · Certificate generation under custody

For #2566 the Linux x64 controller must independently run both isolated
generation masks after building the localcert example. Require its exact
development receipt, checked permissions, certificate and key linkage,
pinned service tool and zero repeat effects. Reject missing, partial,
changed or substituted evidence. Keep the store migration proof separate.
This does not grant service, UI or MCP execution rights or close #2261.

## I5 · Stopped OpenObserve integrity
For #2618 require a named, non-ignored Rust integration success for damaged
metadata, incomplete WAL and refused native return before any all-scope
qualification on Linux. Keep the separate installed OpenObserve transfer and
previous-reader trial. A zero-test filtered run cannot count.

## I6 · Installed certificate visibility
For #2622 compare observer-visible Infrastructure rows with both generated
certificates after authorized setup and again across a gateway restart.
Require exact algorithm, remaining days and status, unchanged provider
files, and a strict positive controller receipt. This is read-only proof
under the existing generated local store test, with no host trust change.

## I7 · Installed transports
For #2660 combine #2657 and #2658 with the #2564 native host verifier.
Derive each SDK receipt scope and helper architecture from the same
Linux kernel profile as the installed pair. Preserve all exact inventory,
denial, viewer, REST and component checks. Exercise on each actual host.
