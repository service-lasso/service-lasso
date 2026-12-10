# SPEC-1973 — Read-only operator telemetry

Active Development under Core #1973 and TUI #190.

TEL-1. Add GET `/api/operator/v2/telemetry` without expanding the closed default
discovery roster. Use the shared admin read projection envelope and snapshot
pagination from SPEC-2066 AP-1, with `limit` (1–25) and `cursor` as the only
query keys. Reuse the actual runtime telemetry snapshot producer. The
bounded page has runtime-scoped rows observed at one server timestamp. Exporter
status includes only configured flags, finite export modes/statuses, interval,
in-flight state, last attempt/result and a bounded HTTP status. API summary
includes actual retained/dropped/observed/mutating counters and buffer capacity.
Finite HTTP status-class and latency-bucket rows expose real observed counts.
A missing or invalid source yields source_unavailable. A zero counter describes
an observed empty buffer. Never send collector locations, headers, payload,
request/trace identities, route strings, attributes, paths or raw reasons.

TEL-2. Require authenticated workspace read and service diagnostic entitlement,
existing Host/Origin admission and actual OAuth read/log scopes when that
transport is configured. Bind page cursors to the effective authenticated actor,
client, profile and scopes in addition to the runtime projection identity. This
read cannot start an exporter or modify any configuration.

TEL-3. Preserve existing stack-runtime, health-check-samples and service
health-history contracts as the authority for runtime uptime, service current
run uptime, restart counts, timestamped check latency, gaps and authorized
incidents. Those already implemented read sources satisfy the corresponding
parts of #1973. The Telemetry screen may read them through their existing
contracts. A runtime summary never substitutes a made-up service observation.

TEL-4. Prove actual producer counts, strict finite metadata, privacy and unknown
source behavior in units. Real Core HTTP proof observes request counters advance,
zero and populated bucket results, configured export metadata without network
export, denied actors/scopes, stale actor cursors and unchanged stack/sample
reads. Include the suites in test:v2 and v2-product E2E. TUI #190 owns its separate
Telemetry screen and platform proof after this Core contract lands.
