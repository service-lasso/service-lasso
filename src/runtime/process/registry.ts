import { createHash, randomUUID } from "node:crypto";
import { open, readFile, realpath, stat, unlink } from "node:fs/promises";
import path from "node:path";
import {
  PROCESS_OWNERSHIP_POLICY,
  PROCESS_OWNERSHIP_SCHEMA_V2,
  MAX_LIFECYCLE_ARRAY_LENGTH,
  MAX_LIFECYCLE_LOCK_BYTES,
  MAX_LIFECYCLE_STRING_CHARS,
  assertSafeLifecycleArtifact,
  readLifecycleDocument,
  resolveVerifiedStateDirectory,
  writeLifecycleDocument,
} from "../state/lifecycle-persistence.js";
import {
  classifyProcessIdentity,
  hashProcessCommandLine,
  inspectProcess,
  type ProcessFingerprint,
  type ProcessIdentityClassification,
  type ProcessInspection,
  type ProcessInspectorDependencies,
} from "./identity.js";

export const PROCESS_REGISTRY_VERSION = 2;
const PROCESS_REGISTRY_FILE_NAME = "processes.json";
const PROCESS_REGISTRY_BACKUP_FILE_NAME = "processes.json.bak";
const WORKSPACE_LIFECYCLE_LOCK_FILE_NAME = "workspace-lifecycle.lock";
const MAX_OWNER_ID_CHARS = 200;
const LOCK_RETRY_MS = 20;
const LOCK_TIMEOUT_MS = 5_000;
const STALE_LOCK_MS = 30_000;
const LEGACY_START_TOLERANCE_MS = 2_000;
let workspaceLockOwnerIdentityPromise: Promise<ProcessFingerprint> | null = null;

export type ProcessOwnerType = "runtime" | "service";
export type ProcessOwnershipLifecycleState = "launching" | "running" | "stopping" | "stopped";

export interface ProcessOwnershipEndpoint {
  name: string;
  url: string;
}

export interface ProcessOwnershipEntry {
  ownerType: ProcessOwnerType;
  ownerId: string;
  serviceId: string | null;
  generationId: string | null;
  workspaceId: string;
  runtimeInstanceId: string | null;
  pid: number | null;
  identity: ProcessFingerprint | null;
  ownerRoot: string;
  processGroup: {
    kind: "none" | "posix" | "windows-job";
    id: string | null;
  };
  allocation: {
    revision: string | null;
    ports: Record<string, number>;
    endpoints: ProcessOwnershipEndpoint[];
  };
  lifecycleState: ProcessOwnershipLifecycleState;
  identityStatus: ProcessIdentityClassification;
  source: "spawn" | "runtime" | "legacy-verified";
  recordedAt: string;
  updatedAt: string;
}

export interface ProcessOwnershipRegistry {
  schemaVersion: typeof PROCESS_OWNERSHIP_SCHEMA_V2;
  version: typeof PROCESS_REGISTRY_VERSION;
  workspaceId: string;
  canonicalWorkspaceRoot: string;
  updatedAt: string;
  entries: ProcessOwnershipEntry[];
}

export interface RecordProcessOwnershipInput {
  ownerType: ProcessOwnerType;
  ownerId: string;
  serviceId?: string | null;
  generationId?: string | null;
  runtimeInstanceId?: string | null;
  pid: number;
  ownerRoot: string;
  allocationRevision?: string | null;
  ports?: Record<string, number>;
  endpoints?: ProcessOwnershipEndpoint[];
  lifecycleState: "launching" | "running";
  source: ProcessOwnershipEntry["source"];
  processGroup?: ProcessOwnershipEntry["processGroup"];
  verifyInspectedProcess?: (identity: ProcessFingerprint) => boolean;
  expectedPrior?: {
    generationId: string | null;
    allocationRevision: string | null;
    pid: number;
    identity: ProcessFingerprint;
  };
}

export interface LegacyProcessOwnershipInput {
  ownerId: string;
  serviceId: string;
  generationId?: string | null;
  runtimeInstanceId?: string | null;
  pid: number;
  startedAt: string;
  command: string;
  expectedExecutablePath?: string | null;
  ownerRoot: string;
  allocationRevision?: string | null;
  ports?: Record<string, number>;
  endpoints?: ProcessOwnershipEndpoint[];
  inspectorDependencies?: ProcessInspectorDependencies;
}

export interface LegacyProcessOwnershipResult {
  status: ProcessIdentityClassification;
  migrated: boolean;
  reason: string;
}

function registryRoot(workspaceRoot: string): string {
  return path.join(path.resolve(workspaceRoot), ".service-lasso");
}

export function getProcessRegistryPath(workspaceRoot: string): string {
  return path.join(registryRoot(workspaceRoot), PROCESS_REGISTRY_FILE_NAME);
}

export function getProcessRegistryBackupPath(workspaceRoot: string): string {
  return path.join(registryRoot(workspaceRoot), PROCESS_REGISTRY_BACKUP_FILE_NAME);
}

export function getWorkspaceLifecycleLockPath(workspaceRoot: string): string {
  return path.join(registryRoot(workspaceRoot), WORKSPACE_LIFECYCLE_LOCK_FILE_NAME);
}

export function resolveWorkspaceProcessId(workspaceRoot: string): string {
  return "slw_" + createHash("sha256").update(path.resolve(workspaceRoot)).digest("hex").slice(0, 16);
}

async function resolveWorkspaceLockOwnerIdentity(): Promise<ProcessFingerprint> {
  const pending = workspaceLockOwnerIdentityPromise ?? (async () => {
    const inspection = await inspectProcess(process.pid);
    if (inspection.status !== "running") {
      throw new Error(`Cannot verify workspace lifecycle lock owner: ${inspection.reason}`);
    }
    return inspection.identity;
  })();
  workspaceLockOwnerIdentityPromise = pending;
  try {
    return await pending;
  } catch (error) {
    if (workspaceLockOwnerIdentityPromise === pending) {
      workspaceLockOwnerIdentityPromise = null;
    }
    throw error;
  }
}

function ownerKey(ownerType: ProcessOwnerType, ownerId: string): string {
  return `${ownerType}:${ownerId}`;
}

function sameWorkspacePath(left: string, right: string): boolean {
  const normalize = (value: string) => {
    const resolved = path.resolve(value);
    return process.platform === "win32" ? resolved.toLowerCase() : resolved;
  };
  return normalize(left) === normalize(right);
}

function boundedString(value: unknown, maxChars: number = MAX_LIFECYCLE_STRING_CHARS): string | null {
  if (typeof value !== "string" || !value.trim() || value.length > maxChars) {
    return null;
  }
  return value;
}

function emptyRegistry(workspaceRoot: string, now = new Date().toISOString()): ProcessOwnershipRegistry {
  const canonicalWorkspaceRoot = path.resolve(workspaceRoot);
  return {
    schemaVersion: PROCESS_OWNERSHIP_SCHEMA_V2,
    version: PROCESS_REGISTRY_VERSION,
    workspaceId: resolveWorkspaceProcessId(canonicalWorkspaceRoot),
    canonicalWorkspaceRoot,
    updatedAt: now,
    entries: [],
  };
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return Boolean(value && typeof value === "object" && !Array.isArray(value));
}

function normalizePorts(value: unknown): Record<string, number> {
  if (!isRecord(value)) {
    return {};
  }
  return Object.fromEntries(
    Object.entries(value).filter(
      ([name, port]) => name.trim() && typeof port === "number" && Number.isInteger(port) && port > 0 && port <= 65535,
    ),
  ) as Record<string, number>;
}

function normalizeEndpoints(value: unknown): ProcessOwnershipEndpoint[] {
  if (!Array.isArray(value)) {
    return [];
  }
  return value.flatMap((entry) => {
    if (!isRecord(entry) || typeof entry.name !== "string" || !entry.name.trim() || typeof entry.url !== "string") {
      return [];
    }
    let sanitizedUrl: string;
    try {
      const parsed = new URL(entry.url);
      parsed.username = "";
      parsed.password = "";
      parsed.search = "";
      parsed.hash = "";
      sanitizedUrl = parsed.toString();
    } catch {
      sanitizedUrl = entry.url
        .replace(/([a-z][a-z0-9+.-]*:\/\/)[^/@\s]+@/i, "$1")
        .replace(/[?#].*$/, "");
    }
    return [{ name: entry.name, url: sanitizedUrl }];
  });
}

function normalizeFingerprint(value: unknown): ProcessFingerprint | null {
  if (!isRecord(value)) {
    return null;
  }
  if (
    typeof value.pid !== "number" ||
    !Number.isInteger(value.pid) ||
    value.pid <= 0 ||
    typeof value.createdAt !== "string" ||
    !Number.isFinite(Date.parse(value.createdAt)) ||
    typeof value.executablePath !== "string" ||
    !value.executablePath ||
    value.executablePath.length > MAX_LIFECYCLE_STRING_CHARS ||
    typeof value.commandHash !== "string" ||
    !/^[a-f0-9]{64}$/.test(value.commandHash)
  ) {
    return null;
  }
  return {
    pid: value.pid,
    createdAt: new Date(value.createdAt).toISOString(),
    executablePath: value.executablePath,
    commandHash: value.commandHash,
  };
}

function isIdentityStatus(value: unknown): value is ProcessIdentityClassification {
  return value === "owned" || value === "not_running" || value === "identity_mismatch" || value === "unknown_owner";
}

function isLifecycleState(value: unknown): value is ProcessOwnershipLifecycleState {
  return value === "launching" || value === "running" || value === "stopping" || value === "stopped";
}

function normalizeProcessGroup(value: unknown, pid: number | null): ProcessOwnershipEntry["processGroup"] {
  if (!isRecord(value)) {
    return { kind: "none", id: null };
  }
  if (value.kind === "posix" && typeof value.id === "string" && /^\d+$/.test(value.id)) {
    const processGroupId = Number(value.id);
    if (processGroupId > 0 && (pid === null || processGroupId === pid)) {
      return { kind: "posix", id: value.id };
    }
  }
  if (value.kind === "windows-job" && typeof value.id === "string" && value.id.trim()) {
    return { kind: "windows-job", id: value.id };
  }
  return { kind: "none", id: null };
}

function normalizeEntry(value: unknown, expectedWorkspaceId: string): ProcessOwnershipEntry | null {
  if (!isRecord(value)) {
    return null;
  }
  const ownerType = value.ownerType === "runtime" || value.ownerType === "service" ? value.ownerType : null;
  const identity = normalizeFingerprint(value.identity);
  const pid = typeof value.pid === "number" && Number.isInteger(value.pid) && value.pid > 0 ? value.pid : null;
  const ownerId = boundedString(value.ownerId, MAX_OWNER_ID_CHARS);
  const workspaceId = boundedString(value.workspaceId, MAX_OWNER_ID_CHARS);
  const ownerRoot = boundedString(value.ownerRoot);
  if (
    !ownerType ||
    !ownerId ||
    !workspaceId ||
    workspaceId !== expectedWorkspaceId ||
    !ownerRoot ||
    !isLifecycleState(value.lifecycleState) ||
    !isIdentityStatus(value.identityStatus) ||
    (value.source !== "spawn" && value.source !== "runtime" && value.source !== "legacy-verified") ||
    typeof value.recordedAt !== "string" ||
    value.recordedAt.length > MAX_LIFECYCLE_STRING_CHARS ||
    typeof value.updatedAt !== "string" ||
    value.updatedAt.length > MAX_LIFECYCLE_STRING_CHARS
  ) {
    return null;
  }
  if (pid !== null && (!identity || identity.pid !== pid)) {
    return null;
  }

  const allocation = isRecord(value.allocation) ? value.allocation : {};
  const serviceId = value.serviceId === null || value.serviceId === undefined
    ? null
    : boundedString(value.serviceId, MAX_OWNER_ID_CHARS);
  const generationId = value.generationId === null || value.generationId === undefined
    ? null
    : boundedString(value.generationId, MAX_OWNER_ID_CHARS);
  const runtimeInstanceId = value.runtimeInstanceId === null || value.runtimeInstanceId === undefined
    ? null
    : boundedString(value.runtimeInstanceId, MAX_OWNER_ID_CHARS);
  if (value.serviceId !== undefined && value.serviceId !== null && serviceId === null) {
    return null;
  }
  if (value.generationId !== undefined && value.generationId !== null && generationId === null) {
    return null;
  }
  if (value.runtimeInstanceId !== undefined && value.runtimeInstanceId !== null && runtimeInstanceId === null) {
    return null;
  }
  return {
    ownerType,
    ownerId,
    serviceId,
    generationId,
    workspaceId,
    runtimeInstanceId,
    pid,
    identity,
    ownerRoot: path.resolve(ownerRoot),
    processGroup: normalizeProcessGroup(value.processGroup, pid),
    allocation: {
      revision: typeof allocation.revision === "string" && allocation.revision.length <= MAX_OWNER_ID_CHARS
        ? allocation.revision
        : null,
      ports: normalizePorts(allocation.ports),
      endpoints: normalizeEndpoints(allocation.endpoints),
    },
    lifecycleState: value.lifecycleState,
    identityStatus: value.identityStatus,
    source: value.source,
    recordedAt: value.recordedAt,
    updatedAt: value.updatedAt,
  };
}

function parseProcessOwnershipEntries(value: unknown, workspaceId: string): ProcessOwnershipEntry[] | null {
  if (!Array.isArray(value) || value.length > MAX_LIFECYCLE_ARRAY_LENGTH) {
    return null;
  }
  const entries = value
    .map((entry) => normalizeEntry(entry, workspaceId))
    .filter((entry): entry is ProcessOwnershipEntry => entry !== null);
  return entries;
}

function wrapProcessOwnershipRegistry(
  workspaceRoot: string,
  updatedAt: string,
  entries: ProcessOwnershipEntry[],
): ProcessOwnershipRegistry {
  const canonicalWorkspaceRoot = path.resolve(workspaceRoot);
  return {
    schemaVersion: PROCESS_OWNERSHIP_SCHEMA_V2,
    version: PROCESS_REGISTRY_VERSION,
    workspaceId: resolveWorkspaceProcessId(canonicalWorkspaceRoot),
    canonicalWorkspaceRoot,
    updatedAt,
    entries,
  };
}

function parseCurrentProcessOwnershipRegistry(workspaceRoot: string, value: unknown): ProcessOwnershipRegistry | null {
  const canonicalWorkspaceRoot = path.resolve(workspaceRoot);
  const workspaceId = resolveWorkspaceProcessId(canonicalWorkspaceRoot);
  if (
    !isRecord(value)
    || value.schemaVersion !== PROCESS_OWNERSHIP_SCHEMA_V2
    || value.version !== PROCESS_REGISTRY_VERSION
    || typeof value.workspaceId !== "string"
    || value.workspaceId !== workspaceId
    || typeof value.canonicalWorkspaceRoot !== "string"
    || !sameWorkspacePath(value.canonicalWorkspaceRoot, canonicalWorkspaceRoot)
    || !Array.isArray(value.entries)
  ) {
    return null;
  }
  const entries = parseProcessOwnershipEntries(value.entries, workspaceId);
  if (!entries) {
    return null;
  }
  return wrapProcessOwnershipRegistry(
    workspaceRoot,
    typeof value.updatedAt === "string" ? value.updatedAt : new Date().toISOString(),
    entries,
  );
}

function parseLegacyProcessOwnershipRegistry(workspaceRoot: string, value: unknown): ProcessOwnershipRegistry | null {
  const canonicalWorkspaceRoot = path.resolve(workspaceRoot);
  const workspaceId = resolveWorkspaceProcessId(canonicalWorkspaceRoot);
  if (!isRecord(value) || value.version !== 1 || !Array.isArray(value.entries)) {
    return null;
  }
  const entries = parseProcessOwnershipEntries(value.entries, workspaceId);
  if (!entries) {
    return null;
  }
  return wrapProcessOwnershipRegistry(
    workspaceRoot,
    typeof value.updatedAt === "string" ? value.updatedAt : new Date().toISOString(),
    entries,
  );
}

export async function readProcessOwnershipRegistry(workspaceRoot: string): Promise<ProcessOwnershipRegistry> {
  const result = await readProcessOwnershipDocument(workspaceRoot);
  return result.document ?? emptyRegistry(workspaceRoot);
}

function readProcessOwnershipDocument(workspaceRoot: string) {
  return readLifecycleDocument(workspaceRoot, PROCESS_OWNERSHIP_POLICY, {
    parseCurrent: (value) => parseCurrentProcessOwnershipRegistry(workspaceRoot, value),
    parseLegacy: (value) => parseLegacyProcessOwnershipRegistry(workspaceRoot, value),
  });
}

// Removal needs the actual primary custody document. A missing or corrupt
// registry and a recovered backup cannot authorize detaching a service tree.
export async function readStrictProcessOwnershipCustody(workspaceRoot: string) {
  // Validate the actual bytes within the existing held lifecycle read, before
  // lossy production normalization. No second path read or empty fallback.
  const strict = (value: unknown, legacy: boolean): ProcessOwnershipRegistry | null => {
    const parsed = legacy ? parseLegacyProcessOwnershipRegistry(workspaceRoot, value)
      : parseCurrentProcessOwnershipRegistry(workspaceRoot, value);
    if (!parsed || !isRecord(value) || !Array.isArray(value.entries)
      || parsed.entries.length !== value.entries.length) return null;
    const owners = new Set<string>();
    for (const row of value.entries) {
      if (!isRecord(row)) return null;
      const normalized = normalizeEntry(row, parsed.workspaceId);
      if (!normalized) return null;
      // Invalid non-null PID must not normalize to null. Running ownership
      // requires a consistent complete fingerprint, even if other rows pass.
      if (row.pid !== null && (typeof row.pid !== "number" || !Number.isSafeInteger(row.pid) || row.pid <= 0)) return null;
      if (row.identity !== null && !normalizeFingerprint(row.identity)) return null;
      if (row.pid === null && row.identity !== null) return null;
      if (row.lifecycleState !== "stopped" && (row.pid === null || row.identity === null)) return null;
      if (row.identityStatus === "owned" && (row.pid === null || row.identity === null)) return null;
      const key = ownerKey(normalized.ownerType, normalized.ownerId);
      if (owners.has(key)) return null;
      owners.add(key);
    }
    return parsed;
  };
  const result = await readLifecycleDocument(workspaceRoot, PROCESS_OWNERSHIP_POLICY, {
    parseCurrent: value => strict(value, false),
    parseLegacy: value => strict(value, true),
    allowCrashBackup: false,
  });
  return { classification: result.inspection.classification, registry: result.document };
}

export async function readProcessOwnershipCustodyForTest(workspaceRoot: string) {
  if (process.env.SERVICE_LASSO_ENABLE_TEST_HOOKS !== "1") {
    throw new Error("Process custody test hooks require SERVICE_LASSO_ENABLE_TEST_HOOKS=1.");
  }
  return await readStrictProcessOwnershipCustody(workspaceRoot);
}

async function atomicWriteRegistry(workspaceRoot: string, registry: ProcessOwnershipRegistry): Promise<void> {
  const canonical = wrapProcessOwnershipRegistry(workspaceRoot, registry.updatedAt, registry.entries);
  await writeLifecycleDocument(workspaceRoot, PROCESS_OWNERSHIP_POLICY, canonical, {
    parseCurrent: (value) => parseCurrentProcessOwnershipRegistry(workspaceRoot, value),
    parseLegacy: (value) => parseLegacyProcessOwnershipRegistry(workspaceRoot, value),
    serialize: (document) => document,
  });
}

async function acquireWorkspaceLifecycleLock(workspaceRoot: string): Promise<() => Promise<void>> {
  const lockPath = getWorkspaceLifecycleLockPath(workspaceRoot);
  await resolveVerifiedStateDirectory(workspaceRoot, PROCESS_OWNERSHIP_POLICY);
  const deadline = Date.now() + LOCK_TIMEOUT_MS;
  const token = randomUUID();
  const ownerIdentity = await resolveWorkspaceLockOwnerIdentity();

  while (true) {
    await assertSafeLifecycleArtifact(workspaceRoot, lockPath, "lock", "process-ownership", MAX_LIFECYCLE_LOCK_BYTES);
    try {
      const handle = await open(lockPath, "wx", 0o600);
      try {
        await handle.writeFile(`${JSON.stringify({
          version: 1,
          token,
          pid: process.pid,
          identity: ownerIdentity,
          acquiredAt: new Date().toISOString(),
        })}\n`, "utf8");
        await handle.sync();
      } finally {
        await handle.close();
      }
      return async () => {
        try {
          await assertSafeLifecycleArtifact(workspaceRoot, lockPath, "lock", "process-ownership", MAX_LIFECYCLE_LOCK_BYTES);
          const current = JSON.parse(await readFile(lockPath, "utf8")) as { token?: unknown };
          if (current.token === token) {
            await unlink(lockPath);
          }
        } catch (error) {
          if ((error as NodeJS.ErrnoException).code !== "ENOENT") {
            throw error;
          }
        }
      };
    } catch (error) {
      if ((error as NodeJS.ErrnoException).code !== "EEXIST") {
        throw error;
      }
      try {
        const lockInfo = await assertSafeLifecycleArtifact(
          workspaceRoot,
          lockPath,
          "lock",
          "process-ownership",
          MAX_LIFECYCLE_LOCK_BYTES,
        );
        if (!lockInfo) {
          continue;
        }
        const lockStat = await stat(lockPath);
        let ownership: ProcessIdentityClassification | "legacy_or_invalid" = "legacy_or_invalid";
        try {
          const lock = JSON.parse(await readFile(lockPath, "utf8")) as { pid?: unknown; identity?: unknown };
          const identity = normalizeFingerprint(lock.identity);
          if (identity && lock.pid === identity.pid) {
            ownership = classifyProcessIdentity(identity, await inspectProcess(identity.pid));
          }
        } catch {
          // Legacy and interrupted lock files retain the bounded stale timeout.
        }

        if (ownership === "not_running" || ownership === "identity_mismatch") {
          await unlink(lockPath);
          continue;
        }
        if (ownership === "legacy_or_invalid" && Date.now() - lockStat.mtimeMs > STALE_LOCK_MS) {
          await unlink(lockPath);
          continue;
        }
      } catch (statError) {
        if ((statError as NodeJS.ErrnoException).code === "ENOENT") {
          continue;
        }
        throw statError;
      }
      if (Date.now() >= deadline) {
        throw new Error("Timed out waiting for workspace lifecycle lock.");
      }
      await new Promise((resolve) => setTimeout(resolve, LOCK_RETRY_MS));
    }
  }
}

export async function withWorkspaceLifecycleLock<T>(
  workspaceRoot: string,
  action: () => Promise<T>,
): Promise<T> {
  const release = await acquireWorkspaceLifecycleLock(workspaceRoot);
  try {
    return await action();
  } finally {
    await release();
  }
}

async function mutateRegistry(
  workspaceRoot: string,
  recipe: (registry: ProcessOwnershipRegistry, now: string) => ProcessOwnershipRegistry,
): Promise<ProcessOwnershipRegistry> {
  return await withWorkspaceLifecycleLock(workspaceRoot, async () => {
    const now = new Date().toISOString();
    const next = recipe(await readProcessOwnershipRegistry(workspaceRoot), now);
    await atomicWriteRegistry(workspaceRoot, next);
    return next;
  });
}

function replaceEntry(registry: ProcessOwnershipRegistry, entry: ProcessOwnershipEntry, now: string): ProcessOwnershipRegistry {
  const key = ownerKey(entry.ownerType, entry.ownerId);
  let retained = registry.entries.filter((candidate) => ownerKey(candidate.ownerType, candidate.ownerId) !== key);
  const excess = retained.length - MAX_LIFECYCLE_ARRAY_LENGTH + 1;
  if (excess > 0) {
    const retiredKeys = new Set(
      retained
        .filter((candidate) =>
          candidate.lifecycleState === "stopped"
          && candidate.pid === null
          && candidate.identity === null
          && candidate.identityStatus !== "unknown_owner")
        .sort((left, right) =>
          left.updatedAt.localeCompare(right.updatedAt)
          || ownerKey(left.ownerType, left.ownerId).localeCompare(ownerKey(right.ownerType, right.ownerId)))
        .slice(0, excess)
        .map((candidate) => ownerKey(candidate.ownerType, candidate.ownerId)),
    );
    retained = retained.filter((candidate) => !retiredKeys.has(ownerKey(candidate.ownerType, candidate.ownerId)));
    // If there are not enough conclusively retired owners, refuse the mutation
    // by entry count here. Leaving it to the persistence validator made the
    // refusal depend on path lengths (long darwin temp roots hit the byte bound
    // first and reported a size error instead of the capacity error).
    if (retained.length >= MAX_LIFECYCLE_ARRAY_LENGTH) {
      throw new Error("Lifecycle state document exceeds the bounded entry count.");
    }
  }
  return {
    schemaVersion: PROCESS_OWNERSHIP_SCHEMA_V2,
    version: PROCESS_REGISTRY_VERSION,
    workspaceId: registry.workspaceId,
    canonicalWorkspaceRoot: registry.canonicalWorkspaceRoot,
    updatedAt: now,
    entries: [
      ...retained,
      entry,
    ].sort((left, right) => ownerKey(left.ownerType, left.ownerId).localeCompare(ownerKey(right.ownerType, right.ownerId))),
  };
}

export async function recordProcessOwnership(
  workspaceRoot: string,
  input: RecordProcessOwnershipInput,
  inspectorDependencies: ProcessInspectorDependencies = {},
): Promise<ProcessOwnershipEntry> {
  const inspection = await inspectProcess(input.pid, inspectorDependencies);
  if (inspection.status !== "running") {
    throw new Error(`Cannot persist process ownership for ${input.ownerType} "${input.ownerId}": ${inspection.reason}.`);
  }
  if (input.verifyInspectedProcess && !input.verifyInspectedProcess(inspection.identity)) {
    throw new Error(`Cannot persist process ownership for ${input.ownerType} "${input.ownerId}": retained process handle changed.`);
  }
  if (
    input.expectedPrior &&
    classifyProcessIdentity(input.expectedPrior.identity, inspection, inspectorDependencies.platform) !== "owned"
  ) {
    throw new Error(`Cannot replace process ownership for ${input.ownerType} "${input.ownerId}": live identity changed.`);
  }

  let recorded!: ProcessOwnershipEntry;
  await mutateRegistry(workspaceRoot, (registry, now) => {
    if (input.verifyInspectedProcess && !input.verifyInspectedProcess(inspection.identity)) {
      throw new Error(`Cannot persist process ownership for ${input.ownerType} "${input.ownerId}": retained process handle changed.`);
    }
    const prior = registry.entries.find(
      (entry) => entry.ownerType === input.ownerType && entry.ownerId === input.ownerId,
    );
    if (input.expectedPrior && (
      !prior ||
      prior.generationId !== input.expectedPrior.generationId ||
      prior.allocation.revision !== input.expectedPrior.allocationRevision ||
      prior.pid !== input.expectedPrior.pid ||
      !prior.identity ||
      classifyProcessIdentity(input.expectedPrior.identity, { status: "running", identity: prior.identity }) !== "owned"
    )) {
      throw new Error(`Cannot replace process ownership for ${input.ownerType} "${input.ownerId}": prior evidence changed.`);
    }
    recorded = {
      ownerType: input.ownerType,
      ownerId: input.ownerId,
      serviceId: input.serviceId ?? (input.ownerType === "service" ? input.ownerId : null),
      generationId: input.generationId ?? null,
      workspaceId: resolveWorkspaceProcessId(workspaceRoot),
      runtimeInstanceId: input.runtimeInstanceId ?? null,
      pid: input.pid,
      identity: inspection.identity,
      ownerRoot: path.resolve(input.ownerRoot),
      processGroup: normalizeProcessGroup(input.processGroup, input.pid),
      allocation: {
        revision: input.allocationRevision ?? null,
        ports: normalizePorts(input.ports),
        endpoints: normalizeEndpoints(input.endpoints),
      },
      lifecycleState: input.lifecycleState,
      identityStatus: "owned",
      source: input.source,
      recordedAt: prior?.recordedAt ?? now,
      updatedAt: now,
    };
    return replaceEntry(registry, recorded, now);
  });
  if (input.expectedPrior && await classifyRegisteredProcess(recorded, inspectorDependencies) !== "owned") {
    throw new Error(`Cannot replace process ownership for ${input.ownerType} "${input.ownerId}": rebound identity changed.`);
  }
  return recorded;
}

export async function transitionProcessOwnership(
  workspaceRoot: string,
  ownerType: ProcessOwnerType,
  ownerId: string,
  lifecycleState: ProcessOwnershipLifecycleState,
  identityStatus?: ProcessIdentityClassification,
  expectedPid?: number,
): Promise<ProcessOwnershipEntry | null> {
  let transitioned: ProcessOwnershipEntry | null = null;
  await mutateRegistry(workspaceRoot, (registry, now) => {
    const current = registry.entries.find((entry) => entry.ownerType === ownerType && entry.ownerId === ownerId);
    if (!current) {
      return { ...registry, updatedAt: now };
    }
    if (expectedPid !== undefined && current.pid !== expectedPid) {
      return { ...registry, updatedAt: now };
    }
    const clearIdentity = lifecycleState === "stopped" && identityStatus !== "unknown_owner";
    transitioned = {
      ...current,
      pid: clearIdentity ? null : current.pid,
      identity: clearIdentity ? null : current.identity,
      lifecycleState,
      identityStatus: identityStatus ?? (clearIdentity ? "not_running" : current.identityStatus),
      updatedAt: now,
    };
    return replaceEntry(registry, transitioned, now);
  });
  return transitioned;
}

export async function findProcessOwnership(
  workspaceRoot: string,
  ownerType: ProcessOwnerType,
  ownerId: string,
): Promise<ProcessOwnershipEntry | null> {
  const registry = await readProcessOwnershipRegistry(workspaceRoot);
  return registry.entries.find((entry) => entry.ownerType === ownerType && entry.ownerId === ownerId) ?? null;
}

export async function classifyRegisteredProcess(
  entry: ProcessOwnershipEntry,
  inspectorDependencies: ProcessInspectorDependencies = {},
): Promise<ProcessIdentityClassification> {
  if (!entry.pid || !entry.identity) {
    return "not_running";
  }
  return classifyProcessIdentity(entry.identity, await inspectProcess(entry.pid, inspectorDependencies), inspectorDependencies.platform);
}

export async function reconcileRegisteredProcess(
  workspaceRoot: string,
  ownerType: ProcessOwnerType,
  ownerId: string,
  inspectorDependencies: ProcessInspectorDependencies = {},
): Promise<ProcessIdentityClassification> {
  const entry = await findProcessOwnership(workspaceRoot, ownerType, ownerId);
  if (!entry) {
    return "not_running";
  }
  const status = await classifyRegisteredProcess(entry, inspectorDependencies);
  if (status !== "owned") {
    await transitionProcessOwnership(workspaceRoot, ownerType, ownerId, status === "unknown_owner" ? entry.lifecycleState : "stopped", status);
  }
  return status;
}

async function legacyExecutableMatches(
  expectedExecutablePath: string | null | undefined,
  command: string,
  actualExecutablePath: string,
  platform: NodeJS.Platform,
): Promise<boolean> {
  const normalize = (value: string) => {
    const normalized = platform === "win32"
      ? path.win32.normalize(value.trim())
      : path.normalize(value.trim());
    return platform === "win32" ? normalized.toLowerCase() : normalized;
  };
  const canonicalize = async (value: string) => normalize(await realpath(value).catch(() => value));
  const actual = await canonicalize(actualExecutablePath);
  if (expectedExecutablePath) {
    return await canonicalize(expectedExecutablePath) === actual;
  }
  const normalizedCommand = platform === "win32" ? command.trim().toLowerCase() : command.trim();
  return normalizedCommand.startsWith(actual);
}

export async function migrateLegacyProcessOwnership(
  workspaceRoot: string,
  input: LegacyProcessOwnershipInput,
): Promise<LegacyProcessOwnershipResult> {
  const inspection: ProcessInspection = await inspectProcess(input.pid, input.inspectorDependencies);
  if (inspection.status !== "running") {
    const status = inspection.status === "not_running" ? "not_running" : "unknown_owner";
    if (status === "not_running") {
      await transitionProcessOwnership(workspaceRoot, "service", input.ownerId, "stopped", status);
    }
    return { status, migrated: false, reason: inspection.reason };
  }

  const platform = input.inspectorDependencies?.platform ?? process.platform;
  const recordedStart = Date.parse(input.startedAt);
  const actualStart = Date.parse(inspection.identity.createdAt);
  const startMatches = Number.isFinite(recordedStart) &&
    Number.isFinite(actualStart) &&
    Math.abs(recordedStart - actualStart) <= LEGACY_START_TOLERANCE_MS;
  const executableMatches = await legacyExecutableMatches(
    input.expectedExecutablePath,
    input.command,
    inspection.identity.executablePath,
    platform,
  );
  const commandMatches = hashProcessCommandLine(input.command) === inspection.identity.commandHash;

  if (!startMatches || !executableMatches || !commandMatches) {
    await transitionProcessOwnership(workspaceRoot, "service", input.ownerId, "stopped", "identity_mismatch");
    return {
      status: "identity_mismatch",
      migrated: false,
      reason: [
        !startMatches ? "creation_time_mismatch" : null,
        !executableMatches ? "executable_mismatch" : null,
        !commandMatches ? "command_mismatch" : null,
      ].filter(Boolean).join(","),
    };
  }

  const prior = await findProcessOwnership(workspaceRoot, "service", input.ownerId);
  const preservedProcessGroup = prior?.pid === input.pid && prior.identity &&
    classifyProcessIdentity(prior.identity, inspection, platform) === "owned"
    ? prior.processGroup
    : undefined;

  await recordProcessOwnership(
    workspaceRoot,
    {
      ownerType: "service",
      ownerId: input.ownerId,
      serviceId: input.serviceId,
      generationId: input.generationId,
      runtimeInstanceId: input.runtimeInstanceId,
      pid: input.pid,
      ownerRoot: input.ownerRoot,
      allocationRevision: input.allocationRevision,
      ports: input.ports,
      endpoints: input.endpoints,
      lifecycleState: "running",
      source: "legacy-verified",
      processGroup: preservedProcessGroup,
    },
    input.inspectorDependencies,
  );
  return { status: "owned", migrated: true, reason: "legacy_identity_verified" };
}
