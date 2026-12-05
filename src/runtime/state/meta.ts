import { mkdir, readFile, writeFile, rename, lstat, rm } from "node:fs/promises";
import { createHash, randomUUID } from "node:crypto";
import { withCrossProcessFileLock } from "../security/cross-process-file-lock.js";
import { ApiError } from "../../server/errors.js";
import { getServiceStatePaths } from "./paths.js";

export interface ServiceMetaPosition {
  x: number;
  y: number;
}

export interface ServiceMetaRecord {
  favorite: boolean;
  dependencyGraphPosition: ServiceMetaPosition | null;
}

export interface PersistedServiceMeta {
  id: string;
  favorite: boolean;
  dependencyGraphPosition: ServiceMetaPosition | null;
}

export interface ServiceMetaPatch {
  favorite?: boolean;
  dependencyGraphPosition?: ServiceMetaPosition | null;
}

export const DEFAULT_SERVICE_META: ServiceMetaRecord = {
  favorite: false,
  dependencyGraphPosition: null,
};

function normalizeMeta(input: unknown): ServiceMetaRecord {
  const candidate = input && typeof input === "object" ? input as Record<string, unknown> : {};
  const positionCandidate =
    candidate.dependencyGraphPosition && typeof candidate.dependencyGraphPosition === "object"
      ? candidate.dependencyGraphPosition as Record<string, unknown>
      : null;

  const x = typeof positionCandidate?.x === "number" ? positionCandidate.x : null;
  const y = typeof positionCandidate?.y === "number" ? positionCandidate.y : null;

  return {
    favorite: candidate.favorite === true,
    dependencyGraphPosition: x !== null && y !== null ? { x, y } : null,
  };
}

export async function readServiceMeta(serviceRoot: string): Promise<ServiceMetaRecord> {
  const paths = getServiceStatePaths(serviceRoot);

  try {
    return normalizeMeta(JSON.parse(await readFile(paths.meta, "utf8")) as unknown);
  } catch {
    return { ...DEFAULT_SERVICE_META };
  }
}

async function writeServiceMetaUnlocked(serviceRoot: string, patch: ServiceMetaPatch): Promise<ServiceMetaRecord> {
  const paths = getServiceStatePaths(serviceRoot);
  const current = await readServiceMeta(serviceRoot);
  const next: ServiceMetaRecord = {
    favorite: patch.favorite ?? current.favorite,
    dependencyGraphPosition:
      patch.dependencyGraphPosition === undefined
        ? current.dependencyGraphPosition
        : patch.dependencyGraphPosition,
  };

  await mkdir(paths.stateRoot, { recursive: true });
  const temporary = `${paths.meta}.${randomUUID()}.tmp`;
  await writeFile(
    temporary,
    JSON.stringify(
      {
        favorite: next.favorite,
        dependencyGraphPosition: next.dependencyGraphPosition,
      },
      null,
      2,
    ),
  );

  // Advance the separate revision before publishing metadata. An interrupted
  // publish invalidates old tokens conservatively, while preserving v1's file shape.
  const revisionTemporary = `${temporary}.revision`;
  try {
    await writeFile(revisionTemporary, randomUUID(), { mode: 0o600 });
    await rename(revisionTemporary, paths.meta + ".revision");
    await rename(temporary, paths.meta);
  } finally {
    await rm(temporary, { force: true });
    await rm(revisionTemporary, { force: true });
  }
  return next;
}

export async function buildPersistedServiceMeta(serviceId: string, serviceRoot: string): Promise<PersistedServiceMeta> {
  const meta = await readServiceMeta(serviceRoot);

  return {
    id: serviceId,
    favorite: meta.favorite,
    dependencyGraphPosition: meta.dependencyGraphPosition,
  };
}

async function readServiceMetaRevisionUnlocked(serviceRoot: string): Promise<{ meta: ServiceMetaRecord; revision: string }> {
  const file = getServiceStatePaths(serviceRoot).meta;
  let bytes: string;
  let nonce = "";
  try {
    const directory = await lstat(getServiceStatePaths(serviceRoot).stateRoot);
    if (!directory.isDirectory() || directory.isSymbolicLink()) throw new Error("invalid metadata directory");
  } catch (error) {
    if ((error as NodeJS.ErrnoException).code === "ENOENT") return { meta: { ...DEFAULT_SERVICE_META }, revision: "meta-" + createHash("sha256").update(serviceRoot + "\0absent").digest("hex") };
    throw new ApiError("source_unavailable", 503, "Metadata is unavailable.");
  }
  try {
    const info = await lstat(file + ".revision");
    if (!info.isFile() || info.isSymbolicLink() || info.size !== 36) throw new Error("invalid revision");
    nonce = await readFile(file + ".revision", "utf8");
    if (!/^[0-9a-f-]{36}$/.test(nonce)) throw new Error("invalid revision");
  } catch (error) {
    if ((error as NodeJS.ErrnoException).code !== "ENOENT") throw new ApiError("source_unavailable", 503, "Metadata revision is unavailable.");
  }
  try {
    const info = await lstat(file);
    if (!info.isFile() || info.isSymbolicLink() || info.size > 4096) throw new Error("invalid metadata");
    bytes = await readFile(file, "utf8");
  } catch (error) {
    if ((error as NodeJS.ErrnoException).code === "ENOENT") return { meta: { ...DEFAULT_SERVICE_META }, revision: "meta-" + createHash("sha256").update(serviceRoot + "\0absent\0" + nonce).digest("hex") };
    throw new ApiError("source_unavailable", 503, "Metadata is unavailable.");
  }
  let value: Record<string, unknown>;
  try {
    value = JSON.parse(bytes);
    const p = value.dependencyGraphPosition as ServiceMetaPosition | null;
    if (typeof value.favorite !== "boolean" || p !== null && (!p || typeof p.x !== "number" || typeof p.y !== "number")) throw new Error();
  } catch { throw new ApiError("source_corrupt", 503, "Metadata is invalid."); }
  const position = value.dependencyGraphPosition as ServiceMetaPosition | null;
  if (position && (!Number.isSafeInteger(position.x) || !Number.isSafeInteger(position.y) || Math.abs(position.x) > 100000 || Math.abs(position.y) > 100000)) {
    throw new ApiError("source_unavailable", 503, "Legacy metadata position is not representable by operator v2.");
  }
  return { meta: normalizeMeta(value), revision: "meta-" + createHash("sha256").update(serviceRoot + "\0" + bytes + "\0" + nonce).digest("hex") };
}

async function withServiceMetaLock<T>(serviceRoot: string, work: () => Promise<T>): Promise<T> {
  const paths = getServiceStatePaths(serviceRoot);
  try {
    await mkdir(paths.stateRoot, { recursive: true });
    const info = await lstat(paths.stateRoot);
    if (!info.isDirectory() || info.isSymbolicLink()) throw new Error("invalid metadata directory");
  } catch { throw new ApiError("source_unavailable", 503, "Metadata is unavailable."); }
  return withCrossProcessFileLock(paths.meta + ".lock", work);
}

export async function writeServiceMeta(serviceRoot: string, patch: ServiceMetaPatch): Promise<ServiceMetaRecord> {
  return withServiceMetaLock(serviceRoot, () => writeServiceMetaUnlocked(serviceRoot, patch));
}

export async function readServiceMetaRevision(serviceRoot: string): Promise<{ meta: ServiceMetaRecord; revision: string }> {
  return withServiceMetaLock(serviceRoot, () => readServiceMetaRevisionUnlocked(serviceRoot));
}

export async function compareAndSwapServiceMeta(serviceRoot: string, expectedRevision: string, patch: ServiceMetaPatch): Promise<{ meta: ServiceMetaRecord; revision: string }> {
  return withServiceMetaLock(serviceRoot, async () => {
    const current = await readServiceMetaRevisionUnlocked(serviceRoot);
    if (current.revision !== expectedRevision) throw new ApiError("revision_conflict", 409, "Metadata changed; refresh before editing.");
    if ((patch.favorite === undefined || patch.favorite === current.meta.favorite) &&
        (patch.dependencyGraphPosition === undefined || JSON.stringify(patch.dependencyGraphPosition) === JSON.stringify(current.meta.dependencyGraphPosition))) return current;
    await writeServiceMetaUnlocked(serviceRoot, patch);
    return readServiceMetaRevisionUnlocked(serviceRoot);
  });
}
