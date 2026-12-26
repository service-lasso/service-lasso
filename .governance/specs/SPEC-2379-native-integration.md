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
