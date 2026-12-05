import { selectArtifactPlatform } from "./artifact-platform.js";
import { artifactCommandArchitectureMismatch } from "./executable-architecture.js";
import path from "node:path";
import { createHash } from "node:crypto";
import { access, chmod, link, lstat, mkdir, open, readFile, rm, unlink, writeFile } from "node:fs/promises";
import { publishExtraction } from "./publish-extraction.js";
import { extractZipSafely } from "../files/safe-zip.js";
import * as tar from "tar";
import type { DiscoveredService, ServiceArchiveArtifact, ServiceArtifactPlatform } from "../../contracts/service.js";
import { getLockedServiceEntry, readServiceLockfile, type ServiceLockfileEntry } from "../lockfile/service-lockfile.js";
import { getServiceStatePaths } from "../state/paths.js";
import type { StartupArtifactAcquisitionHooks } from "../startup/materialization.js";
import { buildServiceMutationDefinitionRevision } from "./definition-revision.js";

export interface AcquiredArtifactState {
  sourceType: "github-release";
  repo: string;
  channel: string | null;
  tag: string | null;
  assetName: string;
  assetUrl: string;
  archiveType: "zip" | "tar.gz" | "tgz";
  archivePath: string;
  extractedPath: string;
  checksumSha256?: string | null;
  command: string | null;
  args: string[];
  checksum: AcquiredArtifactChecksumState | null;
}

export interface AcquiredArtifactChecksumState {
  algorithm: "sha256";
  source: "manifest" | "release-asset";
  expected: string;
  actual: string;
  assetName: string;
  checksumAssetName: string | null;
  verifiedAt: string;
}

interface GitHubReleaseAsset {
  name: string;
  browser_download_url: string;
}

interface GitHubReleaseResponse {
  tag_name?: string;
  assets?: GitHubReleaseAsset[];
}

interface ResolvedArtifactDownload {
  assetName: string;
  assetUrl: string;
  releaseTag: string | null;
  checksumSha256: string | null;
  checksumAssetName: string | null;
  checksumAssetUrl: string | null;
  releaseAssetNames: string[] | null;
}

const TRANSIENT_DOWNLOAD_STATUSES = new Set([408, 429, 500, 502, 503, 504]);
const TRANSIENT_DOWNLOAD_ATTEMPTS = 3;
const TRANSIENT_DOWNLOAD_BACKOFF_MS = 100;

export class ReleaseAcquisitionError extends Error {
  readonly code: "github_release_metadata_rate_limited";
  readonly statusCode = 503;

  constructor() {
    super("github_release_metadata_rate_limited: GitHub release metadata is temporarily rate limited; wait for the public API limit to reset and retry.");
    this.name = "ReleaseAcquisitionError";
    this.code = "github_release_metadata_rate_limited";
  }
}

export class ArtifactPlatformUnsupportedError extends Error {
  readonly code = "artifact_platform_unsupported";
  readonly statusCode = 409;

  constructor(readonly hostTarget: string) {
    super(`Service artifact for "${hostTarget}" is not configured and no "default" artifact entry exists.`);
    this.name = "ArtifactPlatformUnsupportedError";
  }
}

function isTransientDownloadStatus(status: number): boolean {
  return TRANSIENT_DOWNLOAD_STATUSES.has(status);
}

function waitForTransientDownloadRetry(attempt: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, TRANSIENT_DOWNLOAD_BACKOFF_MS * attempt));
}

function isGitHubReleaseMetadataRateLimited(response: Response): boolean {
  if (response.status !== 403) return false;
  return response.headers.get("x-ratelimit-remaining") === "0"
    || response.headers.has("retry-after");
}

async function fetchReleaseAsset(url: string, headers?: Record<string, string>, redirect?: "error"): Promise<Response> {
  let lastNetworkError: unknown = null;
  for (let attempt = 1; attempt <= TRANSIENT_DOWNLOAD_ATTEMPTS; attempt += 1) {
    try {
      const response = await fetch(url, { ...(headers ? { headers } : {}), ...(redirect ? { redirect } : {}) });
      if (response.ok || !isTransientDownloadStatus(response.status) || attempt === TRANSIENT_DOWNLOAD_ATTEMPTS) {
        return response;
      }
    } catch (error) {
      lastNetworkError = error;
      if (attempt === TRANSIENT_DOWNLOAD_ATTEMPTS) throw error;
    }
    await waitForTransientDownloadRetry(attempt);
  }
  throw lastNetworkError ?? new Error("Release asset acquisition exhausted its retry budget.");
}

export interface InstallArtifactCandidateBinding {
  executable: boolean;
  reason: string | null;
  revision: string;
  effects: string[];
}

async function installArtifactBinding(
  service: DiscoveredService,
  resolved: ResolvedArtifactDownload | null,
): Promise<InstallArtifactCandidateBinding> {
  const definitionRevision = await buildServiceMutationDefinitionRevision(service);
  const artifact = service.manifest.artifact;
  if (!artifact || !resolved) {
    const revision = createHash("sha256").update(JSON.stringify({
      serviceId: service.manifest.id,
      manifest: service.manifest,
      artifact: null,
      definitionRevision,
    })).digest("hex");
    return {
      executable: true,
      reason: null,
      revision: `service-install-${revision}`,
      effects: [`apply manifest-owned install materialization for ${service.manifest.id}`],
    };
  }

  const checksum = resolved.checksumSha256?.trim().toLowerCase() ?? null;
  const checksumBound = checksum !== null && /^[0-9a-f]{64}$/u.test(checksum);
  const identity = {
    serviceId: service.manifest.id,
    sourceRepo: artifact.source.repo,
    releaseTag: resolved.releaseTag,
    assetName: resolved.assetName,
    assetUrl: resolved.assetUrl,
    archiveType: getCurrentPlatformArtifact(artifact).definition.archiveType,
    checksumSha256: checksum,
    definitionRevision,
    command: getCurrentPlatformArtifact(artifact).definition.command ?? null,
    args: getCurrentPlatformArtifact(artifact).definition.args ?? [],
  };
  return {
    executable: checksumBound,
    reason: checksumBound ? null : "guarded_install_requires_pinned_sha256",
    revision: `service-install-${createHash("sha256").update(JSON.stringify(identity)).digest("hex")}`,
    effects: checksumBound
      ? [
          `download checksum-bound artifact ${resolved.assetName} for ${service.manifest.id}`,
          `verify artifact sha256 ${checksum}`,
          `apply manifest-owned install materialization for ${service.manifest.id}`,
        ]
      : [`block remote artifact install for ${service.manifest.id} because no pinned sha256 is available`],
  };
}

export async function buildInstallArtifactCandidateBinding(
  service: DiscoveredService,
): Promise<InstallArtifactCandidateBinding> {
  const artifact = service.manifest.artifact;
  if (!artifact) return await installArtifactBinding(service, null);
  const servicesRoot = path.dirname(service.serviceRoot);
  const lockfile = await readServiceLockfile(servicesRoot);
  const lockedEntry = lockfile ? getLockedServiceEntry(service, lockfile) : null;
  const { definition } = getCurrentPlatformArtifact(artifact);
  const resolved = await resolveGitHubReleaseDownload(artifact, definition, lockedEntry);
  return await installArtifactBinding(service, resolved);
}

function normalizeApiBaseUrl(candidate: string | undefined): string {
  return (candidate?.trim() || "https://api.github.com").replace(/\/+$/, "");
}

function githubHeaders(): Record<string, string> {
  const token = process.env.GITHUB_TOKEN?.trim() || process.env.GH_TOKEN?.trim();
  return {
    accept: "application/vnd.github+json",
    "user-agent": "service-lasso-core-runtime",
    ...(token ? { authorization: `Bearer ${token}` } : {}),
  };
}

function getCurrentPlatformArtifact(artifact: ServiceArchiveArtifact): {
  platformKey: string;
  definition: ServiceArtifactPlatform;
} {
  const selected = selectArtifactPlatform(artifact.platforms);
  if (!selected) {
    // A host the manifest does not publish for is a client-visible refusal, not
    // an internal failure: the API maps code/statusCode to 409 instead of 500.
    throw new ArtifactPlatformUnsupportedError(`${process.platform}-${process.arch}`);
  }

  return selected;
}

async function resolveGitHubReleaseDownload(
  artifact: ServiceArchiveArtifact,
  platform: ServiceArtifactPlatform,
  lockedEntry: ServiceLockfileEntry | null,
  releaseMetadataToken?: string,
): Promise<ResolvedArtifactDownload> {
  if (lockedEntry?.assetUrl && !platform.checksum?.assetName) {
    return {
      assetName: lockedEntry.assetName,
      assetUrl: lockedEntry.assetUrl,
      releaseTag: lockedEntry.releaseTag,
      checksumSha256: lockedEntry.checksumSha256 ?? platform.sha256 ?? platform.checksum?.value ?? null,
      checksumAssetName: null,
      checksumAssetUrl: null,
      releaseAssetNames: null,
    };
  }

  if (platform.assetUrl && !platform.checksum?.assetName) {
    return {
      assetName: platform.assetName ?? path.basename(new URL(platform.assetUrl).pathname),
      assetUrl: platform.assetUrl,
      releaseTag: artifact.source.tag ?? artifact.source.channel ?? null,
      checksumSha256: platform.sha256 ?? platform.checksum?.value ?? null,
      checksumAssetName: null,
      checksumAssetUrl: null,
      releaseAssetNames: null,
    };
  }

  const assetName = lockedEntry?.assetName ?? platform.assetName;
  if (!assetName) {
    throw new Error("Artifact platform entry must define assetName when assetUrl is not provided.");
  }

  const apiBaseUrl = normalizeApiBaseUrl(artifact.source.api_base_url);
  const repoPath = artifact.source.repo.trim().replace(/^\/+|\/+$/g, "");
  const pinnedTag = lockedEntry?.releaseTag ?? artifact.source.tag?.trim();
  const releasePath = pinnedTag
    ? "/repos/" + repoPath + "/releases/tags/" + encodeURIComponent(pinnedTag)
    : artifact.source.channel && artifact.source.channel.trim().length > 0 && artifact.source.channel.trim() !== "latest"
      ? "/repos/" + repoPath + "/releases/tags/" + encodeURIComponent(artifact.source.channel.trim())
      : "/repos/" + repoPath + "/releases/latest";
  const metadataUrl = new URL(apiBaseUrl + releasePath);
  // The staging credential must never reach manifest-selected hosts or redirects.
  const useStagingToken = Boolean(releaseMetadataToken?.trim())
    && metadataUrl.origin === "https://api.github.com"
    && !metadataUrl.username && !metadataUrl.password
    && /^\/repos\/[^/]+\/[^/]+\/releases\/(?:latest|tags\/[^/]+)$/u.test(metadataUrl.pathname)
    && !metadataUrl.search && !metadataUrl.hash;
  const headers = useStagingToken
    ? { accept: "application/vnd.github+json", "user-agent": "service-lasso-core-runtime", authorization: `Bearer ${releaseMetadataToken!.trim()}` }
    : githubHeaders();
  const response = await fetchReleaseAsset(metadataUrl.href, headers, useStagingToken ? "error" : undefined);

  if (!response.ok) {
    if (isGitHubReleaseMetadataRateLimited(response)) {
      throw new ReleaseAcquisitionError();
    }
    throw new Error(
      `Failed to resolve GitHub release metadata for "${artifact.source.repo}": ${response.status} ${response.statusText}`,
    );
  }

  const payload = (await response.json()) as GitHubReleaseResponse;
  const asset = payload.assets?.find((candidate) => candidate.name === assetName);
  if (!asset) {
    throw new Error(
      `Release metadata for "${artifact.source.repo}" did not contain asset "${assetName}".`,
    );
  }
  const checksumAssetName = platform.checksum?.assetName?.trim() || null;
  const checksumAsset = checksumAssetName
    ? payload.assets?.find((candidate) => candidate.name === checksumAssetName)
    : null;
  if (checksumAssetName && !checksumAsset) {
    throw new Error(
      `Release metadata for "${artifact.source.repo}" did not contain checksum asset "${checksumAssetName}".`,
    );
  }

  let checksumSha256 = lockedEntry?.checksumSha256 ?? platform.sha256 ?? platform.checksum?.value ?? null;
  if (!checksumSha256 && checksumAssetName && checksumAsset) {
    const checksumContent = await downloadText(checksumAsset.browser_download_url);
    checksumSha256 = findSha256InChecksumFile(
      checksumContent,
      asset.name,
      checksumAssetName,
      (payload.assets ?? []).map((candidate) => candidate.name),
    );
  }

  return {
    assetName: asset.name,
    assetUrl: lockedEntry?.assetUrl ?? platform.assetUrl ?? asset.browser_download_url,
    releaseTag: lockedEntry?.releaseTag ?? (typeof payload.tag_name === "string" ? payload.tag_name : artifact.source.tag ?? artifact.source.channel ?? null),
    checksumSha256,
    checksumAssetName,
    checksumAssetUrl: checksumAsset?.browser_download_url ?? null,
    releaseAssetNames: (payload.assets ?? []).map((candidate) => candidate.name),
  };
}

async function downloadToFile(assetUrl: string, destinationPath: string, exclusive = false): Promise<void> {
  const response = await fetchReleaseAsset(assetUrl, githubHeaders());
  if (!response.ok) {
    throw new Error(`Failed to download service artifact from "${assetUrl}": ${response.status} ${response.statusText}`);
  }

  const bytes = Buffer.from(await response.arrayBuffer());
  await mkdir(path.dirname(destinationPath), { recursive: true });
  if (!exclusive) {
    await writeFile(destinationPath, bytes);
    return;
  }
  const handle = await open(destinationPath, "wx", 0o600);
  try {
    await handle.writeFile(bytes);
    await handle.sync();
  } finally {
    await handle.close();
  }
}

async function syncDirectoryOnPosix(directoryPath: string): Promise<void> {
  if (process.platform === "win32") return;
  const directory = await open(directoryPath, "r");
  try {
    await directory.sync();
  } finally {
    await directory.close();
  }
}

async function downloadText(assetUrl: string): Promise<string> {
  const response = await fetchReleaseAsset(assetUrl, githubHeaders());
  if (!response.ok) {
    throw new Error(`Failed to download service artifact checksum from "${assetUrl}": ${response.status} ${response.statusText}`);
  }

  const bytes = Buffer.from(await response.arrayBuffer());
  if (bytes.length > 1_048_576) {
    throw new Error("Service artifact checksum exceeded the 1 MiB size limit.");
  }
  return bytes.toString("utf8");
}

function normalizeSha256(value: string, context: string): string {
  const normalized = value.trim().toLowerCase();
  if (!/^[a-f0-9]{64}$/.test(normalized)) {
    throw new Error(`Malformed SHA-256 checksum for ${context}.`);
  }
  return normalized;
}

export function findSha256InChecksumFile(
  content: string,
  artifactAssetName: string,
  checksumAssetName: string,
  releaseAssetNames: string[],
): string {
  let parsedEntries = 0;
  let selectedChecksum: string | null = null;
  const seenNames = new Set<string>();
  const allowedNames = new Set(releaseAssetNames.filter((name) => name !== checksumAssetName));
  for (const rawLine of content.split(/\r?\n/)) {
    const line = rawLine.trim();
    if (!line || line.startsWith("#")) {
      continue;
    }

    const match = line.match(/^([A-Fa-f0-9]{64})\s+\*?(.+)$/);
    if (!match) {
      throw new Error(`Malformed checksum asset "${checksumAssetName}": invalid entry.`);
    }

    parsedEntries += 1;
    const [, checksum, filename] = match;
    const normalizedFilename = filename.trim();
    if (
      normalizedFilename.includes("/") ||
      normalizedFilename.includes("\\") ||
      path.basename(normalizedFilename) !== normalizedFilename ||
      normalizedFilename === "." ||
      normalizedFilename === ".."
    ) {
      throw new Error(`Malformed checksum asset "${checksumAssetName}": redirected entry.`);
    }
    if (!allowedNames.has(normalizedFilename)) {
      throw new Error(`Malformed checksum asset "${checksumAssetName}": unexpected entry.`);
    }
    if (seenNames.has(normalizedFilename)) {
      throw new Error(`Malformed checksum asset "${checksumAssetName}": duplicate entry.`);
    }
    seenNames.add(normalizedFilename);
    if (normalizedFilename === artifactAssetName) {
      selectedChecksum = normalizeSha256(
        checksum,
        `artifact "${artifactAssetName}" in checksum asset "${checksumAssetName}"`,
      );
    }
  }

  if (parsedEntries === 0) {
    throw new Error(`Malformed checksum asset "${checksumAssetName}": no SHA-256 entries were found.`);
  }

  if (!selectedChecksum) {
    throw new Error(`Checksum asset "${checksumAssetName}" did not contain an entry for "${artifactAssetName}".`);
  }
  return selectedChecksum;
}

async function verifyArchiveChecksum(
  archivePath: string,
  assetName: string,
  checksum: ServiceArtifactPlatform["checksum"],
  resolved: ResolvedArtifactDownload,
  verifiedActualSha256?: string,
): Promise<AcquiredArtifactChecksumState | null> {
  if (!checksum) {
    if (resolved.checksumSha256) {
      const expected = normalizeSha256(resolved.checksumSha256, `artifact "${assetName}"`);
      const actual = verifiedActualSha256 ?? createHash("sha256").update(await readFile(archivePath)).digest("hex");
      if (actual !== expected) {
        throw new Error(`Service artifact "${assetName}" checksum did not match expected SHA-256.`);
      }

      return {
        algorithm: "sha256",
        source: "manifest",
        expected,
        actual,
        assetName,
        checksumAssetName: null,
        verifiedAt: new Date().toISOString(),
      };
    }

    return null;
  }

  if (checksum.algorithm !== "sha256") {
    throw new Error(`Unsupported service artifact checksum algorithm "${checksum.algorithm}".`);
  }

  if (checksum.value && checksum.assetName) {
    throw new Error("Artifact checksum must declare either value or assetName, not both.");
  }

  if (!checksum.value && !checksum.assetName) {
    throw new Error("Artifact checksum must declare value or assetName.");
  }

  let expected: string;
  let source: AcquiredArtifactChecksumState["source"];
  if (checksum.value) {
    expected = normalizeSha256(checksum.value, `artifact "${assetName}"`);
    source = "manifest";
  } else {
    if (!checksum.assetName || !resolved.checksumSha256) {
      throw new Error(`Artifact checksum asset "${checksum.assetName}" could not be resolved to an exact SHA-256.`);
    }
    expected = normalizeSha256(resolved.checksumSha256, `artifact "${assetName}" from checksum asset "${checksum.assetName}"`);
    source = "release-asset";
  }

  const actual = verifiedActualSha256 ?? createHash("sha256").update(await readFile(archivePath)).digest("hex");
  if (actual !== expected) {
    throw new Error(`Checksum mismatch for service artifact "${assetName}".`);
  }

  return {
    algorithm: "sha256",
    source,
    expected,
    actual,
    assetName,
    checksumAssetName: resolved.checksumAssetName,
    verifiedAt: new Date().toISOString(),
  };
}

async function extractArchive(
  archivePath: string,
  archiveType: ServiceArtifactPlatform["archiveType"],
  destinationPath: string,
  destinationPrepared = false,
): Promise<void> {
  if (!destinationPrepared) {
    await rm(destinationPath, { recursive: true, force: true });
    await mkdir(destinationPath, { recursive: true });
  }

  if (archiveType === "zip") {
    await extractZipSafely(archivePath, destinationPath);
    return;
  }

  await tar.extract({
    file: archivePath,
    cwd: destinationPath,
  });
}

async function ensurePosixArtifactCommandExecutable(extractedPath: string, command: string | undefined): Promise<void> {
  if (process.platform === "win32" || !command) return;
  if (!command.startsWith("./") && !command.startsWith(".\\")) return;
  const commandPath = path.resolve(extractedPath, command);
  const relativePath = path.relative(extractedPath, commandPath);
  if (!relativePath || relativePath.startsWith("..") || path.isAbsolute(relativePath)) {
    throw new Error("Artifact command must be a contained file within its extracted artifact root.");
  }
  const details = await lstat(commandPath);
  if (!details.isFile() || details.isSymbolicLink()) {
    throw new Error("Artifact command must resolve to a contained regular file.");
  }
  await chmod(commandPath, (details.mode & 0o777) | 0o500);
}

async function fileExists(targetPath: string): Promise<boolean> {
  try {
    await access(targetPath);
    return true;
  } catch {
    return false;
  }
}

export async function acquireInstallArtifact(
  service: DiscoveredService,
  hooks?: StartupArtifactAcquisitionHooks,
  expectedCandidateRevision?: string,
  releaseMetadataToken?: string,
): Promise<AcquiredArtifactState | null> {
  const artifact = service.manifest.artifact;
  if (!artifact) {
    return null;
  }

  const servicesRoot = path.dirname(service.serviceRoot);
  const lockfile = await readServiceLockfile(servicesRoot);
  const lockedEntry = lockfile ? getLockedServiceEntry(service, lockfile) : null;
  const { definition } = getCurrentPlatformArtifact(artifact);
  const resolved = await resolveGitHubReleaseDownload(artifact, definition, lockedEntry, releaseMetadataToken);
  if (expectedCandidateRevision) {
    const binding = await installArtifactBinding(service, resolved);
    if (!binding.executable || binding.revision !== expectedCandidateRevision) {
      throw new Error(`The install artifact candidate for "${service.manifest.id}" changed after guarded preflight.`);
    }
  }
  const paths = getServiceStatePaths(service.serviceRoot);
  const releaseSegment = (resolved.releaseTag ?? "latest").replace(/[^\w.-]+/g, "_");
  const archivePath = path.join(paths.artifacts, releaseSegment, resolved.assetName);
  const extractedPath = path.join(paths.extracted, "current");

  const plan = hooks ? await hooks.prepare({ archivePath }) : null;
  let checksum: AcquiredArtifactChecksumState | null;
  let selectedExtractedPath = extractedPath;
  if (plan) {
    const transactionHooks = hooks!;
    if (!(await fileExists(archivePath))) {
      await transactionHooks.prepareArchiveDownload(plan.actionId);
      await downloadToFile(resolved.assetUrl, plan.archiveTempPath, true);
      let archiveEvidence = await transactionHooks.recordArchive(plan.actionId, plan.archiveTempPath);
      checksum = await verifyArchiveChecksum(
        plan.archiveTempPath,
        resolved.assetName,
        definition.checksum,
        resolved,
        archiveEvidence.digest,
      );
      try {
        await link(plan.archiveTempPath, archivePath);
        await syncDirectoryOnPosix(path.dirname(archivePath));
      } catch (error) {
        if ((error as NodeJS.ErrnoException).code !== "EEXIST") throw error;
        archiveEvidence = await transactionHooks.recordArchive(plan.actionId, archivePath);
        checksum = await verifyArchiveChecksum(
          archivePath,
          resolved.assetName,
          definition.checksum,
          resolved,
          archiveEvidence.digest,
        );
      } finally {
        await unlink(plan.archiveTempPath).catch(() => undefined);
        await syncDirectoryOnPosix(path.dirname(archivePath));
      }
    } else {
      const archiveEvidence = await transactionHooks.recordArchive(plan.actionId, archivePath);
      checksum = await verifyArchiveChecksum(
        archivePath,
        resolved.assetName,
        definition.checksum,
        resolved,
        archiveEvidence.digest,
      );
    }
    await transactionHooks.prepareExtraction(plan.actionId);
    await extractArchive(archivePath, definition.archiveType, plan.extractionStagingPath, true);
    await transactionHooks.recordArchive(plan.actionId, archivePath);
    await transactionHooks.beforeExtractionPublish(plan.actionId);
    await publishExtraction(plan.extractionStagingPath, plan.extractionPath);
    await transactionHooks.afterExtractionPublish(plan.actionId);
    selectedExtractedPath = plan.extractionPath;
  } else {
    await mkdir(path.dirname(archivePath), { recursive: true });
    if (!(await fileExists(archivePath))) {
      await downloadToFile(resolved.assetUrl, archivePath);
    }
    checksum = await verifyArchiveChecksum(archivePath, resolved.assetName, definition.checksum, resolved);
    await extractArchive(archivePath, definition.archiveType, extractedPath);
  }

  await ensurePosixArtifactCommandExecutable(selectedExtractedPath, definition.command);
  const architectureMismatch = await artifactCommandArchitectureMismatch(selectedExtractedPath, definition.command);
  if (architectureMismatch) {
    throw new Error(
      `Service artifact "${resolved.assetName}" for ${service.manifest.id} cannot run on this host: ${architectureMismatch}.`,
    );
  }

  const acquired: AcquiredArtifactState = {
    sourceType: artifact.source.type,
    repo: artifact.source.repo,
    channel: artifact.source.channel ?? null,
    tag: resolved.releaseTag,
    assetName: resolved.assetName,
    assetUrl: resolved.assetUrl,
    archiveType: definition.archiveType,
    archivePath,
    extractedPath: selectedExtractedPath,
    checksumSha256: resolved.checksumSha256,
    command: definition.command ?? null,
    args: definition.args ?? [],
    checksum,
  };
  if (plan) await hooks!.complete(plan.actionId, acquired);
  return acquired;
}
