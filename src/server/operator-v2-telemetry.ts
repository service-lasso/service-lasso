import type { RuntimeTelemetryPreview } from "../runtime/operator/telemetry.js";
import { ApiError } from "./errors.js";

const statusClasses = ["1xx", "2xx", "3xx", "4xx", "5xx", "unknown"] as const;
const latencyBuckets = ["lt_50ms", "50_249ms", "250_999ms", "1s_plus"] as const;

function unavailable(): never {
  throw new ApiError("source_unavailable", 503, "The telemetry source is unavailable.");
}

function count(value: number): number {
  if (!Number.isSafeInteger(value) || value < 0) unavailable();
  return value;
}

function finite<T extends string>(value: string, allowed: readonly T[]): T {
  if (!allowed.includes(value as T)) unavailable();
  return value as T;
}

function timestamp(value: string | null): string | null {
  if (value === null) return null;
  if (!Number.isFinite(Date.parse(value)) || new Date(value).toISOString() !== value) unavailable();
  return value;
}

function status(value: number | null): number | null {
  if (value !== null && (!Number.isInteger(value) || value < 100 || value > 599)) unavailable();
  return value;
}

function buckets<T extends string, K extends "api_status" | "api_latency">(
  rows: Array<{ key: string; count: number }>, allowed: readonly T[], kind: K, observedAt: string,
) {
  if (!Array.isArray(rows) || rows.length > allowed.length) unavailable();
  const seen = new Set<string>();
  return rows.map(row => {
    if (!row) unavailable();
    const bucket = finite(row.key, allowed);
    if (seen.has(bucket)) unavailable();
    seen.add(bucket);
    return { kind, rowId: `${kind}-${bucket}`, scope: "runtime", observedAt, bucket, count: count(row.count) };
  });
}

/** Projects the existing telemetry snapshot without retaining request or export material. */
export function projectOperatorTelemetry(telemetry: RuntimeTelemetryPreview | null | undefined, observedAt: string) {
  timestamp(observedAt);
  if (!telemetry) unavailable();
  const { apiRequestSummary: summary, apiRequestBuffer: buffer, exporter, continuousExport: continuous, exportPreview } = telemetry;
  if (!summary || !buffer || !exporter || !continuous || !exportPreview) unavailable();
  const retained = count(summary.retainedCount);
  const dropped = count(summary.droppedCount);
  const capacity = count(buffer.capacity);
  if (retained > capacity || retained !== count(buffer.retainedCount) || dropped !== count(buffer.droppedCount) ||
      count(summary.totalObservedCount) !== retained + dropped || count(summary.mutatingCount) > retained) unavailable();
  const statuses = buckets(summary.statusClasses, statusClasses, "api_status", observedAt);
  const latencies = buckets(summary.latencyBuckets, latencyBuckets, "api_latency", observedAt);
  if (statuses.reduce((sum, row) => sum + row.count, 0) !== retained || latencies.reduce((sum, row) => sum + row.count, 0) !== retained) unavailable();
  if (typeof exporter.endpointConfigured !== "boolean" || typeof continuous.headersConfigured !== "boolean" || typeof continuous.inFlight !== "boolean") unavailable();
  const intervalMs = continuous.intervalMs === null ? null : count(continuous.intervalMs);
  if (intervalMs === 0) unavailable();
  return [
    { kind: "exporter", rowId: "telemetry-exporter", scope: "runtime", observedAt,
      status: finite(exporter.status, ["disabled", "configured"]), endpointConfigured: exporter.endpointConfigured,
      exportMode: finite(exportPreview.mode, ["disabled", "dry_run", "export_configured"]),
      continuousStatus: finite(continuous.status, ["disabled", "configured", "running"]),
      headersConfigured: continuous.headersConfigured, intervalMs, inFlight: continuous.inFlight,
      lastAttemptAt: timestamp(continuous.lastAttemptAt),
      lastStatus: continuous.lastStatus === null ? null : finite(continuous.lastStatus, ["not_sent", "sent", "failed", "blocked"]),
      exporterStatusCode: status(continuous.exporterStatusCode) },
    { kind: "api_summary", rowId: "telemetry-api-summary", scope: "runtime", observedAt,
      capacity, retainedCount: retained, droppedCount: dropped, totalObservedCount: summary.totalObservedCount,
      mutatingCount: summary.mutatingCount, serviceCount: count(exportPreview.serviceCount),
      signalCount: count(exportPreview.signalCount) },
    ...statuses, ...latencies,
  ];
}
