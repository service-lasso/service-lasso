# SPEC-2364 — measured operator inventory health

Development; issue #2364. No release, deployment or live lifecycle changes.

- H1: Each authorized operator inventory refresh projects current configured health checks using the existing evaluator, matching Details. Explicit process checks use the existing process health contract; running alone without a declared check never implies healthy.
- H2: A missing check is `not_configured`; an unavailable lifecycle is `unknown`. Failed configured probes report `unhealthy`; a subsequent refresh observes recovery. Never reuse a historical healthy result as current health.
- H3: Projection reads do not persist health history or execute lifecycle actions. Keep closed status DTOs free of probe details, URLs and credentials.
- P1: Prove real isolated HTTP success/failure/recovery, explicit process behavior, absent check and stale history rejection, inventory/detail consistency and no history writes. Read-only inspect existing five running services; do not restart the user runtime for proof.

Implementation bounds: each API instance coalesces matching concurrent reads and caches completed observations for at most one second. Definition/lifecycle/environment changes invalidate the binding. At most four checks run concurrently; each service divides a two-second timeout budget across its checks, and more than sixteen aggregate checks are unavailable. No arbitrary command checks are introduced.

Evidence (2026-12-26): `npm run build` passed. `node --test tests/operator-v2-health-routes.test.js tests/operator-v2-routes.test.js tests/operator-v2-contract.test.js tests/health-timeouts.test.js` passed 17 tests before the additional concurrency proof; the focused file also proves twelve distinct observations with exactly four simultaneous real HTTP requests and coalesced duplicate reads. Existing user runtime at `127.0.0.1:17884` was inspected read-only: inventory reported unknown for @nginx, @secretsbroker, @serviceadmin, @traefik and echo-service while their existing Details route measured healthy for all five. This identifies the omitted inventory field; it is baseline evidence, not execution of changed bytes in the user runtime. No runtime restart or user-state change was performed.

Review correction: retain only a SHA-256 binding digest, cap admission at 64 queued observations, and expire queued admission after two seconds. Existing HTTP/TCP/UDP timeout fields use milliseconds; the observation budget uses those same units.
