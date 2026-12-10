import { createHash } from "node:crypto";
import { access, cp, lstat, mkdtemp, mkdir, readFile, readdir, realpath, rename, rm, writeFile } from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { extractZipSafely } from "../files/safe-zip.js";
import type {
  ServiceCatalogInstallRequest,
  ServiceCatalogInstallResponse,
  ServiceCatalogInstallResult,
  ServiceCatalogInstallSelection,
} from "../../contracts/api.js";
import type { ServiceManifest } from "../../contracts/service.js";
import { appendAuditEvent } from "../audit/store.js";
import { discoverServices } from "../discovery/discoverServices.js";
import { validateServiceManifest } from "../discovery/validateManifest.js";
import { upsertOperatorInboxItem } from "../operator/inbox.js";
import { listServiceCatalogPackageReleases } from "./service-catalog.js";

export interface InstallServiceCatalogSelectionsOptions {
  servicesRoot: string;
  workspaceRoot: string;
  catalogUrl?: string;
  githubApiBaseUrl?: string;
  actor?: string;
  request: ServiceCatalogInstallRequest;
  /** Internal v2 binding; never populated from a public install request. */
  pinnedArchive?: CatalogArchiveBinding;
}

export interface CatalogArchiveBinding {
  packageId: string; version: string; assetName: string; sourceRepository: string; downloadUrl: string; sha256: string; serviceId: string; serviceVersion: string;
}

const catalogArchiveLimits = {
  rejectUnsafeEntries: true,
  maxEntries: 4_096,
  maxExpandedBytes: 256 * 1024 * 1024,
};
const maxCatalogDownloadBytes = 64 * 1024 * 1024;

interface ArchiveManifest {
  manifest: ServiceManifest;
  manifestPath: string;
  contentRoot: string;
}

function nowIso(): string {
  return new Date().toISOString();
}

function githubHeaders(): Record<string, string> {
  const token = process.env.GITHUB_TOKEN?.trim() || process.env.GH_TOKEN?.trim();
  return {
    accept: "application/octet-stream, application/vnd.github+json",
    "user-agent": "service-lasso-core-runtime",
    ...(token ? { authorization: `Bearer ${token}` } : {}),
  };
}

async function pathExists(targetPath: string): Promise<boolean> {
  try {
    await access(targetPath);
    return true;
  } catch {
    return false;
  }
}

async function lstatIfPresent(targetPath: string) {
  try {
    return await lstat(targetPath);
  } catch (error) {
    if ((error as NodeJS.ErrnoException).code === "ENOENT") return null;
    throw error;
  }
}

function normalizeSelection(value: unknown): ServiceCatalogInstallSelection {
  if (!value || typeof value !== "object" || Array.isArray(value)) {
    throw new Error("Catalog install selections must be JSON objects.");
  }
  const record = value as Record<string, unknown>;
  const packageId = typeof record.packageId === "string" ? record.packageId.trim() : "";
  if (!packageId) {
    throw new Error("Catalog install selections require packageId.");
  }
  return {
    packageId,
    version: typeof record.version === "string" && record.version.trim() ? record.version.trim() : undefined,
    assetName: typeof record.assetName === "string" && record.assetName.trim() ? record.assetName.trim() : undefined,
  };
}

function normalizeSelections(request: ServiceCatalogInstallRequest): ServiceCatalogInstallSelection[] {
  const rawSelections = Array.isArray(request.selections)
    ? request.selections
    : request.packageId
      ? [request]
      : [];
  const selections = rawSelections.map(normalizeSelection);
  if (selections.length === 0) {
    throw new Error("Catalog install request requires at least one selection.");
  }
  return selections;
}

function resolveDirectServiceRoot(servicesRoot: string, serviceId: string): string {
  const resolvedRoot = path.resolve(servicesRoot);
  const serviceRoot = path.resolve(resolvedRoot, serviceId);
  if (path.dirname(serviceRoot) !== resolvedRoot || path.basename(serviceRoot) !== serviceId) {
    throw new Error(`Service id "${serviceId}" must be a portable direct-child service identifier.`);
  }
  return serviceRoot;
}

async function assertSafeInstallDestination(servicesRoot: string, serviceRoot: string): Promise<void> {
  const rootStat = await lstatIfPresent(servicesRoot);
  if (!rootStat) return;
  if (!rootStat.isDirectory() || rootStat.isSymbolicLink()) {
    throw new Error("Configured services root must be a real directory for catalog install.");
  }
  const serviceStat = await lstatIfPresent(serviceRoot);
  if (!serviceStat) return;
  if (!serviceStat.isDirectory() || serviceStat.isSymbolicLink()) {
    throw new Error("Catalog install destination must be a real direct-child directory.");
  }
  if (path.dirname(await realpath(serviceRoot)) !== await realpath(servicesRoot)) {
    throw new Error("Catalog install destination escapes the configured services root.");
  }
}

async function findServiceManifestPaths(root: string): Promise<string[]> {
  const discovered: string[] = [];
  async function visit(directory: string): Promise<void> {
    const entries = await readdir(directory, { withFileTypes: true });
    for (const entry of entries) {
      const entryPath = path.join(directory, entry.name);
      if (entry.isDirectory()) {
        await visit(entryPath);
      } else if (entry.isFile() && entry.name === "service.json") {
        discovered.push(entryPath);
      }
    }
  }

  await visit(root);
  return discovered;
}

async function readArchiveManifest(stagingRoot: string, archivePath: string): Promise<ArchiveManifest> {
  const manifestPaths = await findServiceManifestPaths(stagingRoot);
  if (manifestPaths.length === 0) {
    throw new Error(`Service archive ${archivePath} does not contain service.json.`);
  }
  if (manifestPaths.length > 1) {
    throw new Error(`Service archive ${archivePath} contains multiple service.json files.`);
  }

  const manifestPath = manifestPaths[0];
  const parsed = JSON.parse(await readFile(manifestPath, "utf8")) as unknown;
  return {
    manifest: validateServiceManifest(parsed, manifestPath),
    manifestPath,
    contentRoot: path.dirname(manifestPath),
  };
}

async function downloadArchive(downloadUrl: string, archivePath: string, publicOnly = false): Promise<void> {
  const response = await fetch(downloadUrl, { headers: publicOnly ? { "user-agent": "service-lasso-core-runtime" } : githubHeaders(), ...(publicOnly ? { signal: AbortSignal.timeout(30_000) } : {}) });
  if (!response.ok) {
    throw new Error(`Catalog archive download returned ${response.status} ${response.statusText}`.trim());
  }
  if (publicOnly) {
    if (!response.body || Number(response.headers.get("content-length")) > maxCatalogDownloadBytes) {
      await response.body?.cancel();
      throw new Error("Catalog archive exceeds its size limit.");
    }
    const reader = response.body.getReader();
    const chunks: Uint8Array[] = [];
    let size = 0;
    try {
      while (true) {
        const { done, value } = await reader.read();
        if (done) break;
        size += value.byteLength;
        if (size > maxCatalogDownloadBytes) throw new Error("Catalog archive exceeds its size limit.");
        chunks.push(value);
      }
    } finally { await reader.cancel().catch(() => undefined); }
    await writeFile(archivePath, Buffer.concat(chunks));
  } else await writeFile(archivePath, Buffer.from(await response.arrayBuffer()));
}

async function recordCatalogInstallEvent(input: {
  workspaceRoot: string;
  actor: string;
  result: ServiceCatalogInstallResult;
}): Promise<void> {
  const serviceId = input.result.serviceId ?? input.result.packageId;
  const audit = await appendAuditEvent({
    workspaceRoot: input.workspaceRoot,
    source: "runtime-api",
    action: "catalog.service.install",
    actor: input.actor,
    subject: serviceId,
    serviceId: input.result.serviceId ?? undefined,
    outcome: input.result.ok ? "success" : "failure",
    statusCode: input.result.ok ? 200 : 409,
    summary: `Catalog install ${input.result.state} for ${serviceId}.`,
    reason: input.result.reason ?? null,
    metadata: {
      packageId: input.result.packageId,
      version: input.result.version ?? null,
      assetName: input.result.assetName ?? null,
      state: input.result.state,
    },
  });
  input.result.auditId = audit.id;

  await upsertOperatorInboxItem(input.workspaceRoot, {
    dedupeKey: `catalog-install:${input.result.packageId}:${input.result.version ?? "default"}`,
    title: input.result.ok ? "Catalog service installed" : "Catalog service install needs attention",
    summary: input.result.ok
      ? `Installed ${serviceId} from catalog package ${input.result.packageId}.`
      : `Catalog package ${input.result.packageId} ended as ${input.result.state}.`,
    details: input.result.reason,
    type: input.result.ok ? "service" : "error",
    severity: input.result.ok ? "success" : input.result.state === "skipped/conflict" ? "warning" : "error",
    source: "runtime",
    relatedTarget: {
      serviceId,
      auditId: input.result.auditId ?? undefined,
      route: "/api/catalog/install",
    },
    observedAt: nowIso(),
  });
}

async function installOneSelection(
  options: InstallServiceCatalogSelectionsOptions,
  selection: ServiceCatalogInstallSelection,
): Promise<ServiceCatalogInstallResult> {
  const progress: ServiceCatalogInstallResult["progress"] = ["pending"];
  let tempRoot: string | null = null;

  try {
    const releases = await listServiceCatalogPackageReleases(selection.packageId, {
      catalogUrl: options.catalogUrl,
      githubApiBaseUrl: options.githubApiBaseUrl,
      publicOnly: Boolean(options.pinnedArchive),
    });
    const selectedVersion = selection.version
      ? releases.versions.find((version) => version.tag === selection.version || version.version === selection.version)
      : releases.defaultVersion;
    if (!selectedVersion) {
      throw new Error(`No matching release version found for catalog package ${selection.packageId}.`);
    }

    if (options.pinnedArchive && (!releases.package.approved || selectedVersion.draft || (selectedVersion.prerelease && !releases.package.defaultVersionPolicy.allowPrerelease))) throw new Error("Catalog release is not approved for installation.");
    const selectedAsset = selection.assetName
      ? selectedVersion.assets.find((asset) => asset.name === selection.assetName)
      : selectedVersion.selectedAsset;
    if (!selectedAsset?.downloadUrl) {
      throw new Error(`No downloadable archive asset found for catalog package ${selection.packageId}.`);
    }

    const pinned = options.pinnedArchive;
    if (pinned && (pinned.packageId !== selection.packageId || pinned.version !== selectedVersion.version || pinned.assetName !== selectedAsset.name || !selectedAsset.selected || pinned.sourceRepository !== `${releases.package.repository.owner}/${releases.package.repository.name}` || pinned.downloadUrl !== selectedAsset.downloadUrl)) throw new Error("Catalog archive binding changed.");
    if (pinned && (path.basename(selectedAsset.name) !== selectedAsset.name || !/^[A-Za-z0-9][A-Za-z0-9._-]*\.zip$/i.test(selectedAsset.name))) throw new Error("Unsafe catalog archive name.");
    tempRoot = await mkdtemp(path.join(os.tmpdir(), "service-lasso-catalog-install-"));
    const archivePath = path.join(tempRoot, selectedAsset.name);
    const stagingRoot = path.join(tempRoot, "staging");
    progress.push("downloading");
    await downloadArchive(selectedAsset.downloadUrl, archivePath, Boolean(pinned));

    if (pinned && createHash("sha256").update(await readFile(archivePath)).digest("hex") !== pinned.sha256) throw new Error("Catalog archive checksum changed.");
    progress.push("validating");
    await extractZipSafely(archivePath, stagingRoot, undefined, pinned ? catalogArchiveLimits : undefined);
    const archive = await readArchiveManifest(stagingRoot, archivePath);
    if (typeof archive.manifest.version !== "string" || archive.manifest.version.trim() === "") {
      throw new Error(`Catalog archive for ${selection.packageId} must include a non-empty service version.`);
    }

    if (pinned && (archive.manifest.id !== pinned.serviceId || archive.manifest.version !== pinned.serviceVersion)) throw new Error("Catalog archive manifest changed.");
    const serviceRoot = resolveDirectServiceRoot(options.servicesRoot, archive.manifest.id);
    await assertSafeInstallDestination(options.servicesRoot, serviceRoot);
    const conflictPath = await pathExists(path.join(serviceRoot, "service.json"))
      ? path.join(serviceRoot, "service.json")
      : await pathExists(serviceRoot)
        ? serviceRoot
        : null;
    if (conflictPath) {
      progress.push("skipped/conflict");
      return {
        packageId: selection.packageId,
        version: selectedVersion.version,
        assetName: selectedAsset.name,
        serviceId: archive.manifest.id,
        serviceVersion: archive.manifest.version,
        state: "skipped/conflict",
        ok: false,
        progress,
        targetPath: serviceRoot,
        conflict: { kind: conflictPath.endsWith("service.json") ? "target_manifest_exists" : "target_directory_exists", path: conflictPath },
        reason: "A service with this id already exists and was not overwritten.",
      };
    }

    progress.push("copying");
    await mkdir(options.servicesRoot, { recursive: true });
    if (pinned) {
      await assertSafeInstallDestination(options.servicesRoot, serviceRoot);
      const publication = await mkdtemp(path.join(path.dirname(path.resolve(options.servicesRoot)), ".catalog-install-"));
      try {
        for (const entry of await readdir(archive.contentRoot)) await cp(path.join(archive.contentRoot, entry), path.join(publication, entry), { recursive: true, errorOnExist: true, force: false });
        await assertSafeInstallDestination(options.servicesRoot, serviceRoot);
        if (await lstatIfPresent(serviceRoot)) throw new Error("Catalog destination already exists.");
        // The v2 caller holds workspace mutation coordination through publication.
        await rename(publication, serviceRoot);
      } finally { await rm(publication, { recursive: true, force: true }); }
    } else await cp(archive.contentRoot, serviceRoot, { recursive: true, errorOnExist: true, force: false });

    progress.push("registered");
    const discovered = await discoverServices(options.servicesRoot);
    if (!discovered.some((service) => service.manifest.id === archive.manifest.id)) {
      throw new Error(`Installed catalog service "${archive.manifest.id}" could not be rediscovered.`);
    }

    return {
      packageId: selection.packageId,
      version: selectedVersion.version,
      assetName: selectedAsset.name,
      serviceId: archive.manifest.id,
      serviceVersion: archive.manifest.version,
      state: "registered",
      ok: true,
      progress,
      targetPath: serviceRoot,
      conflict: null,
      reason: null,
    };
  } catch (error) {
    progress.push("failed");
    return {
      packageId: selection.packageId,
      version: selection.version ?? null,
      assetName: selection.assetName ?? null,
      serviceId: null,
      serviceVersion: null,
      state: "failed",
      ok: false,
      progress,
      targetPath: null,
      conflict: null,
      reason: options.pinnedArchive ? "Catalog service install failed validation or publication." : error instanceof Error ? error.message : "Catalog service install failed.",
    };
  } finally {
    if (tempRoot) {
      await rm(tempRoot, { recursive: true, force: true });
    }
  }
}

export async function installServiceCatalogSelections(
  options: InstallServiceCatalogSelectionsOptions,
): Promise<ServiceCatalogInstallResponse> {
  const selections = normalizeSelections(options.request);
  const actor = options.actor?.trim() || "service-admin";
  const results: ServiceCatalogInstallResult[] = [];

  for (const selection of selections) {
    const result = await installOneSelection(options, selection);
    await recordCatalogInstallEvent({ workspaceRoot: options.workspaceRoot, actor, result });
    results.push(result);
  }

  return {
    install: {
      ok: results.every((result) => result.ok),
      state: results.every((result) => result.ok)
        ? "completed"
        : results.some((result) => result.ok)
          ? "partial"
          : "failed",
      results,
      summary: {
        total: results.length,
        registered: results.filter((result) => result.state === "registered").length,
        failed: results.filter((result) => result.state === "failed").length,
        conflicts: results.filter((result) => result.state === "skipped/conflict").length,
      },
    },
  };
}

/** Resolve and inspect the actual release archive before issuing confirmation. */
export async function inspectCatalogArchive(packageId: string, options: { catalogUrl?: string; githubApiBaseUrl?: string; version?: string; assetName?: string } = {}): Promise<CatalogArchiveBinding> {
  const releases = await listServiceCatalogPackageReleases(packageId, { ...options, publicOnly: true });
  const release = options.version ? releases.versions.find(item => item.version === options.version) : releases.defaultVersion;
  if (!releases.package.approved || !release || release.draft || (release.prerelease && !releases.package.defaultVersionPolicy.allowPrerelease)) throw new Error("Catalog release is unavailable.");
  const asset = options.assetName ? release.assets.find(item => item.name === options.assetName && item.selected) : release.selectedAsset;
  if (!asset?.downloadUrl || !/^[A-Za-z0-9][A-Za-z0-9._-]*\.zip$/i.test(asset.name)) throw new Error("Catalog archive is unavailable.");
  const tempRoot = await mkdtemp(path.join(os.tmpdir(), "service-lasso-catalog-preview-"));
  try {
    const archivePath = path.join(tempRoot, asset.name);
    await downloadArchive(asset.downloadUrl, archivePath, true);
    const sha256 = createHash("sha256").update(await readFile(archivePath)).digest("hex");
    const staging = path.join(tempRoot, "staging");
    await extractZipSafely(archivePath, staging, undefined, catalogArchiveLimits);
    const archive = await readArchiveManifest(staging, archivePath);
    resolveDirectServiceRoot(tempRoot, archive.manifest.id);
    if (!archive.manifest.version) throw new Error("Catalog service version is required.");
    return { packageId, sourceRepository: `${releases.package.repository.owner}/${releases.package.repository.name}`, version: release.version, assetName: asset.name, downloadUrl: asset.downloadUrl, sha256, serviceId: archive.manifest.id, serviceVersion: archive.manifest.version };
  } finally { await rm(tempRoot, { recursive: true, force: true }); }
}
