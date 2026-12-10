import test from 'node:test';
import assert from 'node:assert/strict';
import { buildApiRequestTelemetryPreview, buildRuntimeTelemetryPreview } from '../dist/runtime/operator/telemetry.js';
import { projectOperatorTelemetry } from '../dist/server/operator-v2-telemetry.js';

const observedAt = '2026-12-07T09:00:00.000Z';
const request = (statusCode, durationMs, mutating = false) => buildApiRequestTelemetryPreview({
  method: mutating ? 'POST' : 'GET', routeGroup: 'services', routeTemplate: '/api/services/:serviceId',
  statusCode, durationMs, mutating,
});

test('TEL-1 projects actual empty and populated producer counters', () => {
  const empty = projectOperatorTelemetry(buildRuntimeTelemetryPreview([], [], { capacity: 64 }, {}), observedAt);
  assert.deepEqual(empty.map(row => row.kind), ['exporter', 'api_summary']);
  assert.equal(empty[1].totalObservedCount, 0);
  const source = buildRuntimeTelemetryPreview([{ serviceId: 'source-service', signals: [] }],
    [request(200, 12), request(404, 94), request(503, 311, true), request(202, 1100, true)],
    { capacity: 64, droppedCount: 7 }, {});
  const rows = projectOperatorTelemetry(source, observedAt);
  assert.deepEqual(rows[1], { kind: 'api_summary', rowId: 'telemetry-api-summary', scope: 'runtime', observedAt,
    capacity: 64, retainedCount: 4, droppedCount: 7, totalObservedCount: 11, mutatingCount: 2, serviceCount: 1, signalCount: 4 });
  assert.deepEqual(rows.filter(row => row.kind === 'api_status').map(row => [row.bucket, row.count]), [['2xx', 2], ['4xx', 1], ['5xx', 1]]);
  assert.deepEqual(new Set(rows.filter(row => row.kind === 'api_latency').map(row => row.bucket)),
    new Set(['lt_50ms', '50_249ms', '250_999ms', '1s_plus']));
  assert.ok(rows.every(row => row.observedAt === observedAt && row.scope === 'runtime'));
});

test('TEL-1 exposes real exporter status without collector or raw telemetry material', () => {
  const canary = 'PRIVATE_TELEMETRY_CANARY';
  const source = buildRuntimeTelemetryPreview([{ serviceId: canary, signals: [{ kind: 'metric', name: canary, attributes: { secret: canary } }] }],
    [request(200, 10)], { capacity: 64 }, {
      SERVICE_LASSO_OTEL_ENABLED: '1', OTEL_EXPORTER_OTLP_ENDPOINT: `https://${canary}.invalid/traces`,
      OTEL_EXPORTER_OTLP_HEADERS: `authorization=${canary}`, SERVICE_LASSO_OTEL_EXPORT_MODE: 'export',
      SERVICE_LASSO_OTEL_CONTINUOUS_EXPORT: '1',
    }, { running: true, intervalMs: 10000, inFlight: false, lastAttemptAt: observedAt,
      lastResult: { status: 'failed', exporterStatusCode: 503, reason: canary } });
  const rows = projectOperatorTelemetry(source, observedAt);
  assert.equal(rows[0].status, 'configured');
  assert.equal(rows[0].continuousStatus, 'running');
  assert.equal(rows[0].endpointConfigured, true);
  assert.equal(rows[0].headersConfigured, true);
  assert.equal(rows[0].lastStatus, 'failed');
  assert.equal(rows[0].exporterStatusCode, 503);
  assert.doesNotMatch(JSON.stringify(rows), /PRIVATE_TELEMETRY_CANARY|attributes|traceId|routeTemplate|reason|https:/);
});

test('TEL-1 refuses missing or malformed sources and unknown source buckets', () => {
  const unavailable = error => error.code === 'source_unavailable' && error.statusCode === 503 && !error.message.includes('PRIVATE');
  for (const source of [undefined, null, {}]) {
    assert.throws(() => projectOperatorTelemetry(source, observedAt), unavailable);
  }
  for (const mutate of [
    source => source.apiRequestSummary.statusClasses = null,
    source => source.apiRequestSummary.latencyBuckets = [null],
    source => source.apiRequestSummary.retainedCount = -1,
    source => source.apiRequestSummary.totalObservedCount = 8,
    source => source.apiRequestSummary.statusClasses.push({ key: 'PRIVATE_CANARY', count: 1 }),
    source => source.apiRequestSummary.latencyBuckets.push({ key: 'lt_50ms', count: 1 }),
    source => source.apiRequestSummary.mutatingCount = 3,
    source => source.continuousExport.lastAttemptAt = 'yesterday',
    source => source.continuousExport.exporterStatusCode = 999,
  ]) {
    const source = buildRuntimeTelemetryPreview([], [request(200, 10)], { capacity: 64 }, {});
    mutate(source);
    assert.throws(() => projectOperatorTelemetry(source, observedAt), unavailable);
  }
});
