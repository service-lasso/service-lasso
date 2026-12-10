# Service Health History

Service Lasso records a bounded per-service health transition history in each service state directory.

## State File

Health transitions are persisted at:

```text
<service-root>/.state/health.json
```

The file contains:

- `serviceId`
- `updatedAt`
- `transitions[]`, capped to the most recent 50 entries by default

Each transition records:

- `status`: `healthy` or `unhealthy`
- `checkType`: `process`, `http`, `tcp`, `file`, `variable`, `provider`, or `unknown`
- `observed`: safe target metadata such as URL without query strings, TCP host/port, service-relative file path, or variable name
- `reason`: stable transition reason
- `detail`: bounded health summary
- `at`: observation timestamp

Repeated identical status/check/reason observations update `updatedAt` without appending another transition. A new transition is appended when health status, check type, or reason changes.

## API

```text
GET /api/services/{serviceId}/health
GET /api/services/{serviceId}/health/history
GET /api/services/{serviceId}
```

`GET /api/services/{serviceId}/health` evaluates the service health and records a transition when state changes. The response includes the current `health` result and the updated `history`.

`GET /api/services/{serviceId}/health/history` reads the persisted transition history without running a new health check.

Service detail responses include `service.healthHistory`.

## CLI

```text
service-lasso health history [serviceId] [--services-root <path>] [--workspace-root <path>] [--json]
```

Without `serviceId`, the command lists persisted health history for all discovered services.

## Regression Summary

Diagnostics bundles derive a compact health regression summary from recent persisted transitions. The summary includes:

- `firstFailure`: earliest unhealthy transition in the selected bundle scope, or `null`
- `latestState`: latest transition in the selected bundle scope, or `null`
- `flappingCount`: number of healthy/unhealthy status changes
- `impactedServiceIds`: services with any failure or flapping
- per-service transition count, first failure, latest state, flapping count, and impacted flag

## Safety

Health history is operator-facing metadata only. It must not store raw secret values, credential payloads, provider tokens, private keys, cookies, passwords, environment values, or recovery material.

HTTP observed targets strip query strings, fragments, and URL credentials before persistence. Variable health checks persist only a variable key when the expression is a simple `${NAME}` reference; other expressions are recorded as `<expression>`.

## Scheduled HTTP observations

Managed source-stack start/restart enables the existing monitor by default;
`SERVICE_LASSO_MONITOR=0` disables it. The monitor probes installed, configured,
running services every 30 seconds. `monitoring.enabled` and
`restartPolicy.enabled` must both be true for this existing monitor path.
The default managed HTTP daemons (Echo, NGINX, Traefik and Admin) enable observation with `onCrash: false` and
`onUnhealthy: false`, so an unhealthy response records failure without restarting
the process. `monitoring.intervalSeconds` does not override the monitor's global
timer; the ordinary cadence is 30 seconds.

The passive `GET /api/operator/v2/health-check-samples` endpoint exposes real
per-check elapsed times and outcomes. Reading samples does not trigger probes;
startup readiness and explicit health evaluations are separate observation
sources. Samples remain bounded, process-local observations rather than durable
transition history, and an empty sample list is not a healthy result.

HTTP coverage includes Echo's health listener, NGINX `/health`, Traefik `/ping`,
Admin `/`, optional Caddy `/health`, Node Sample `/health`, and OpenObserve
`/healthz`. Optional Caddy, Node Sample and OpenObserve retain readiness checks
without opting into scheduled monitoring. Admin's pinned `2026.12.10-5af1452` release serves its real static root
before and after onboarding; it has no dedicated health endpoint. Its HTTP root
check proves UI listener/static readiness, while its retained process check and
Core setup state describe separate concerns. Secrets Broker uses production
local IPC. PHP is a runtime provider, not a managed HTTP daemon; neither receives
an invented HTTP probe.


Operator/v2 `GET /api/operator/v2/services/{id}/health-history` projects this same transition file as bounded, newest-first metadata without check details (#2065).
