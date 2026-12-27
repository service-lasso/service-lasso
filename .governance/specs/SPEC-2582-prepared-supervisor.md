# Development · #2582 · Prepared supervisor entry

## C1 · Single owned gateway
Under #2454 and #2517 allow explicit internal --prepared-checkout once,
only on Linux with the managed Broker, enrolled and acknowledged local
operator, no durable autostart and previously configured baseline. Reject
validation-only, stdio, command custody, alternate channels, writable mode,
supervised handover and conflicting or repeated flags. Never accept this
through a public API, environment toggle or installed default. Validate
the live binding under the existing supervisor lease before process start.
Start through the reviewed prepared transaction before announcing ready.
No new grant, network acquisition, configuration or setup action.

## C2 · Behavioral proof
Use a generated private workspace, actual catalog Broker, HTTP configuration
and owned services with empty PATH. Exercise pending and missing-input
refusal, ordinary boot, successful explicit boot and clean stop, late
failure and retry. Retain hard-kill and preexisting-owner Core cases.
Keep full bootstrap compensation, normal launcher, cold install, other
hosts and production migration independently gated.
