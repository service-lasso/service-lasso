# Development · #2614 · Guarded setup operation identity

## S1 · Actual SDK
Extend SPEC-2261 and SPEC-2571 on the #2379 integration. For both the declared
dependency chain and the installed localcert fresh-store case, read the completed
operation as its Configuration actor. Require the same operation identity and
successful terminal status after fresh gateway startup and idempotent replay.
Refuse foreign role lookup. A late cancellation cannot undo effects. Preserve
the exact single execution witness and the private generated file snapshot.
Do not grant new authority or exercise trust installation.

## S2 · Automation
Require observations after both journeys, reject absent or altered witnesses
and retain independent generated-store checks. This qualifies only the named
Linux trials. Other provider, platform and release gates remain independent.
