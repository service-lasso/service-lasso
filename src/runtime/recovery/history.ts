import { randomUUID } from "node:crypto";
import { mkdir, readFile, rename, rm, writeFile } from "node:fs/promises";
import type { DiscoveredService } from "../../contracts/service.js";
import { getServiceStatePaths } from "../state/paths.js";
import type { ServiceMonitorEvent } from "./monitor.js";
import type { ServiceHookPhase } from "./hooks.js";

export const DEFAULT_RECOVERY_HISTORY_LIMIT = 100;

export type ServiceRecoveryHistoryEventKind = "monitor" | "doctor" | "restart" | "hook";

export interface ServiceRecoveryStepResult {
  phase?: string;
  name: string;
  command: string;
  ok: boolean;
  exitCode: number | null;
  timedOut: boolean;
  failurePolicy: string;
  stdout: string;
  stderr: string;
  startedAt: string;
  finishedAt: string;
}

export interface ServiceRecoveryMonitorHistoryEvent {
  kind: "monitor";
  serviceId: string;
  action: ServiceMonitorEvent["action"];
  reason: ServiceMonitorEvent["reason"];
  message: string;
  at: string;
}

export interface ServiceRecoveryDoctorHistoryEvent {
  kind: "doctor";
  serviceId: string;
  ok: boolean;
  blocked: boolean;
  steps: ServiceRecoveryStepResult[];
  at: string;
}

export interface ServiceRecoveryRestartHistoryEvent {
  kind: "restart";
  serviceId: string;
  ok: boolean;
  message: string;
  at: string;
}

export interface ServiceRecoveryHookHistoryEvent {
  kind: "hook";
  serviceId: string;
  phase: ServiceHookPhase | string;
  ok: boolean;
  blocked: boolean;
  steps: ServiceRecoveryStepResult[];
  at: string;
}

export type ServiceRecoveryHistoryEvent =
  | ServiceRecoveryMonitorHistoryEvent
  | ServiceRecoveryDoctorHistoryEvent
  | ServiceRecoveryRestartHistoryEvent
  | ServiceRecoveryHookHistoryEvent;

export interface ServiceRecoveryHistoryState {
  serviceId: string;
  updatedAt: string;
  events: ServiceRecoveryHistoryEvent[];
}

const recoveryHistoryAppendQueues = new Map<string, Promise<void>>();

function nowIso(): string {
  return new Date().toISOString();
}

function stringOr(value: unknown, fallback: string): string {
  return typeof value === "string" ? value : fallback;
}

function booleanOr(value: unknown, fallback: boolean): boolean {
  return typeof value === "boolean" ? value : fallback;
}

function normalizeStepArray(value: unknown): ServiceRecoveryStepResult[] {
  return Array.isArray(value) ? value.filter((entry) => entry && typeof entry === "object") as ServiceRecoveryStepResult[] : [];
}

function normalizeEvent(value: unknown, fallbackServiceId: string): ServiceRecoveryHistoryEvent | null {
  if (!value || typeof value !== "object" || Array.isArray(value)) {
    return null;
  }

  const record = value as Record<string, unknown>;
  const kind = record.kind;
  const serviceId = stringOr(record.serviceId, fallbackServiceId);
  const at = stringOr(record.at, nowIso());

  if (kind === "monitor") {
    return {
      kind,
      serviceId,
      action: stringOr(record.action, "skip") as ServiceMonitorEvent["action"],
      reason: stringOr(record.reason, "not_configured") as ServiceMonitorEvent["reason"],
      message: stringOr(record.message, ""),
      at,
    };
  }

  if (kind === "doctor") {
    return {
      kind,
      serviceId,
      ok: booleanOr(record.ok, false),
      blocked: booleanOr(record.blocked, false),
      steps: normalizeStepArray(record.steps),
      at,
    };
  }

  if (kind === "restart") {
    return {
      kind,
      serviceId,
      ok: booleanOr(record.ok, false),
      message: stringOr(record.message, ""),
      at,
    };
  }

  if (kind === "hook") {
    return {
      kind,
      serviceId,
      phase: stringOr(record.phase, "unknown"),
      ok: booleanOr(record.ok, false),
      blocked: booleanOr(record.blocked, false),
      steps: normalizeStepArray(record.steps),
      at,
    };
  }

  return null;
}

export function normalizeServiceRecoveryHistoryState(input: unknown, serviceId: string): ServiceRecoveryHistoryState {
  if (!input || typeof input !== "object" || Array.isArray(input)) {
    return {
      serviceId,
      updatedAt: nowIso(),
      events: [],
    };
  }

  const record = input as Record<string, unknown>;
  return {
    serviceId,
    updatedAt: stringOr(record.updatedAt, nowIso()),
    events: Array.isArray(record.events)
      ? record.events.flatMap((entry) => {
          const normalized = normalizeEvent(entry, serviceId);
          return normalized ? [normalized] : [];
        })
      : [],
  };
}

function validRecoveryHistorySource(input: unknown, serviceId: string): boolean {
  if (!input || typeof input !== "object" || Array.isArray(input)) return false;
  const state = input as Partial<ServiceRecoveryHistoryState>;
  return state.serviceId === serviceId && typeof state.updatedAt === "string" && Number.isFinite(Date.parse(state.updatedAt)) &&
    Array.isArray(state.events) && state.events.every(event => {
      if (!event || event.serviceId !== serviceId || typeof event.at !== "string" || !Number.isFinite(Date.parse(event.at))) return false;
      if (event.kind === "monitor") return typeof event.action === "string" && typeof event.reason === "string";
      if (!["doctor", "restart", "hook"].includes(event.kind) || typeof event.ok !== "boolean") return false;
      if (event.kind === "restart") return true;
      return typeof event.blocked === "boolean" && Array.isArray(event.steps) && event.steps.every(step => step && typeof step.ok === "boolean");
    });
}

export async function readServiceRecoveryHistory(service: DiscoveredService, options: { strict?: boolean } = {}): Promise<ServiceRecoveryHistoryState> {
  const paths = getServiceStatePaths(service.serviceRoot);

  try {
    const input = JSON.parse(await readFile(paths.recovery, "utf8")) as unknown;
    if (options.strict && !validRecoveryHistorySource(input, service.manifest.id)) throw new Error("Invalid recovery history source.");
    return normalizeServiceRecoveryHistoryState(input, service.manifest.id);
  } catch (error) {
    if ((error as NodeJS.ErrnoException).code === "ENOENT") {
      return normalizeServiceRecoveryHistoryState(null, service.manifest.id);
    }
    throw new Error(`Recovery history for "${service.manifest.id}" is unreadable or invalid.`, { cause: error });
  }
}

export async function writeServiceRecoveryHistory(
  service: DiscoveredService,
  state: ServiceRecoveryHistoryState,
): Promise<ServiceRecoveryHistoryState> {
  const paths = getServiceStatePaths(service.serviceRoot);
  const nextState = {
    ...state,
    serviceId: service.manifest.id,
    updatedAt: state.updatedAt || nowIso(),
  };

  await mkdir(paths.stateRoot, { recursive: true });
  const temporaryPath = `${paths.recovery}.${process.pid}.${randomUUID()}.tmp`;
  try {
    await writeFile(temporaryPath, JSON.stringify(nextState, null, 2), { encoding: "utf8", mode: 0o600 });
    await rename(temporaryPath, paths.recovery);
  } finally {
    await rm(temporaryPath, { force: true }).catch(() => undefined);
  }

  return nextState;
}

async function appendServiceRecoveryHistoryEventsWithoutQueue(
  service: DiscoveredService,
  events: ServiceRecoveryHistoryEvent[],
  limit = DEFAULT_RECOVERY_HISTORY_LIMIT,
): Promise<ServiceRecoveryHistoryState> {
  const existing = await readServiceRecoveryHistory(service);
  if (events.length === 0) {
    return existing;
  }

  const updatedAt = nowIso();
  return await writeServiceRecoveryHistory(service, {
    serviceId: service.manifest.id,
    updatedAt,
    events: [
      ...existing.events,
      ...events.map((event) => ({
        ...event,
        serviceId: service.manifest.id,
      })),
    ].slice(-Math.max(1, limit)),
  });
}

export async function appendServiceRecoveryHistoryEvents(
  service: DiscoveredService,
  events: ServiceRecoveryHistoryEvent[],
  limit = DEFAULT_RECOVERY_HISTORY_LIMIT,
): Promise<ServiceRecoveryHistoryState> {
  const paths = getServiceStatePaths(service.serviceRoot);
  const previousAppend = recoveryHistoryAppendQueues.get(paths.recovery) ?? Promise.resolve();
  const appendOperation = previousAppend
    .catch(() => undefined)
    .then(() => appendServiceRecoveryHistoryEventsWithoutQueue(service, events, limit));

  const settledAppend = appendOperation.then(() => undefined, () => undefined);
  recoveryHistoryAppendQueues.set(paths.recovery, settledAppend);

  try {
    return await appendOperation;
  } finally {
    if (recoveryHistoryAppendQueues.get(paths.recovery) === settledAppend) {
      recoveryHistoryAppendQueues.delete(paths.recovery);
    }
  }
}
