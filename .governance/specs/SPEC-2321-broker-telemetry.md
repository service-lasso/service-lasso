# Broker dashboard telemetry (#2321)

Active under #2248, #2266 and #2317, SPEC-2202 R5.

1. Accept authenticated workspace readers for GET on the literal and encoded
   Secrets Broker operations/telemetry aliases only. Check both the worker
   decision and supervisor request. Other reads retain their existing roles.
2. Use the supervisor's enrolled private client, existing timeout, size and
   concurrency limits and the fixed GET /v1/telemetry operation from #2266.
   No caller-selected path, body, token, export, or upstream headers. Validate
   the pinned metadata contract and reject unknown or unsafe material.
3. Exercise actual pinned Broker response, malformed response, denied role,
   absent and stopped peer, recovery and the Admin consumer. Keep qualification
   unavailable for untested fields or platforms. No live state or promotion.
