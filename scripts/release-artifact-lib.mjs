import { createHash } from "node:crypto";
import {
  cp,
  mkdir,
  lstat,
  mkdtemp,
  readFile,
  readdir,
  rm,
  stat,
  writeFile,
} from "node:fs/promises";
import { spawn } from "node:child_process";
import os from "node:os";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import {
  ZipArchive,
  addLocalFileToArchive,
  addLocalFolderToArchive,
  extractZipSafely,
} from "../dist/runtime/files/safe-zip.js";
import { assertScope, REQUIRED_GA_PLATFORMS } from "./ga-platform-scope-lib.mjs";
import { HISTORICAL_RELEASE_PLATFORMS } from "./release-asset-policy.mjs";
import { stagingStage, stagingAssertionAsync, stagingViolation } from "./staging-diagnostics.mjs";
import { stagePtyHelpers } from "./pty-helper-release.mjs";
import { getNpmCommand } from "./npm-command-lib.mjs";
import {
  getReleaseVersion,
  readRootPackageJson,
  RELEASE_VERSION_ENV,
} from "./release-version-lib.mjs";
import { consumeReleaseMetadataToken, stageOperatorTools, verifyRetainedOperatorTools, assertStableProviderPins, CURRENT_CLI_RELEASE, CURRENT_TUI_RELEASE } from "./operator-tool-packaging-lib.mjs";

export const RELEASE_FILES = [
  "LICENSE",
  "README.md",
  "package.json",
  "package-lock.json",
  "dist",
  "packages/core",
];

const RELEASE_CORE_PACKAGE_FILES = [
  "README.md",
  "package.json",
  "index.js",
  "index.d.ts",
  "cli.js",
];

export const DEFAULT_BUNDLED_SERVICE_IDS = [
  "@java",
  "@localcert",
  "@nginx",
  "@traefik",
  "@node",
  "@secretsbroker",
  "echo-service",
  "@serviceadmin",
];

export async function ensureBuildOutput(repoRoot) {
  const distPath = path.join(repoRoot, "dist", "index.js");
  await stat(distPath);
  return distPath;
}

export function getArtifactName(version) {
  return `service-lasso-${version}`;
}

export function getBundledArtifactName(version) {
  return `service-lasso-bundled-${version}`;
}

async function copyReleasePath(repoRoot, artifactRoot, relativePath) {
  const sourcePath = path.join(repoRoot, relativePath);
  const targetPath = path.join(artifactRoot, relativePath);

  await mkdir(path.dirname(targetPath), { recursive: true });
  await cp(sourcePath, targetPath, { recursive: true });
}

async function writeReleaseManifest({
  repoRoot,
  artifactRoot,
  artifactName,
  version,
  artifactKind = "bounded-runtime-download",
  shippedFiles = [...RELEASE_FILES, "node_modules"],
  runtimeRoots = {
    servicesRoot: "provided by the operator/consumer at runtime",
    workspaceRoot: "provided by the operator/consumer at runtime",
  },
  notes = [
    "This artifact is a bounded runtime download, not a finished npm publish payload.",
    "Only pinned on-demand client provider metadata is included; baseline service trees and workspace data are not bundled.",
    "The private core wrapper package remains a scaffold around the current built runtime.",
    "Production runtime dependencies are installed into node_modules so the staged artifact can boot directly.",
  ],
  bundledServices = [],
  operatorTools = false,
}) {
  const packageJson = await readRootPackageJson(repoRoot);
  await writeFile(
    path.join(artifactRoot, "package.json"),
    `${JSON.stringify({ ...packageJson, version }, null, 2)}\n`,
    "utf8",
  );

  const packageLockPath = path.join(artifactRoot, "package-lock.json");
  const packageLock = JSON.parse(await readFile(packageLockPath, "utf8"));
  packageLock.version = version;
  if (packageLock.packages?.[""]) {
    packageLock.packages[""].version = version;
  }
  await writeFile(
    packageLockPath,
    `${JSON.stringify(packageLock, null, 2)}\n`,
    "utf8",
  );

  const manifest = {
    artifactName,
    version,
    versionSource: process.env[RELEASE_VERSION_ENV]?.trim()
      ? RELEASE_VERSION_ENV
      : "package.json",
    node: packageJson.engines?.node ?? ">=22",
    packageBoundary: "@service-lasso/service-lasso",
    artifactKind,
    shippedFiles,
    entrypoints: {
      runtime: "dist/index.js",
      corePackage: "packages/core/index.js",
      cli: "packages/core/cli.js",
    },
    runtimeRoots,
    ...(operatorTools ? { operatorToolsManifest: "operator-tools/manifest.json" } : {}),
    ...(bundledServices.length > 0 ? { bundledServices } : {}),
    notes,
  };

  await writeFile(
    path.join(artifactRoot, "release-artifact.json"),
    `${JSON.stringify(manifest, null, 2)}\n`,
    "utf8",
  );

  return manifest;
}

function npmPackageNameFromLockPath(lockPath) {
  const marker = "node_modules/";
  const index = lockPath.lastIndexOf(marker);
  return index >= 0 ? lockPath.slice(index + marker.length) : "";
}

function npmPurl(name, version) {
  if (name.startsWith("@")) {
    const [scope, packageName] = name.split("/");
    return `pkg:npm/${encodeURIComponent(scope)}/${encodeURIComponent(packageName)}@${encodeURIComponent(version)}`;
  }
  return `pkg:npm/${encodeURIComponent(name)}@${encodeURIComponent(version)}`;
}

export async function writeArtifactSBOM({
  artifactRoot,
  artifactName,
  version,
  artifactKind,
  lockPath = path.join(artifactRoot, "package-lock.json"),
}) {
  const lock = JSON.parse(await readFile(lockPath, "utf8"));
  const components = new Map();
  for (const [lockPath, definition] of Object.entries(lock.packages ?? {})) {
    const name = npmPackageNameFromLockPath(lockPath);
    if (!name || !definition?.version || definition.dev === true) continue;
    const purl = npmPurl(name, definition.version);
    components.set(purl, {
      type: "library",
      "bom-ref": purl,
      name,
      version: definition.version,
      purl,
    });
  }
  const rootPurl = npmPurl("@service-lasso/service-lasso", version);
  const sbom = {
    bomFormat: "CycloneDX",
    specVersion: "1.6",
    version: 1,
    metadata: {
      component: {
        type: "application",
        "bom-ref": rootPurl,
        name: "@service-lasso/service-lasso",
        version,
        purl: rootPurl,
      },
      properties: [
        { name: "service-lasso:artifact-kind", value: artifactKind },
        { name: "service-lasso:artifact-name", value: artifactName },
        { name: "service-lasso:package-manager", value: "npm" },
      ],
    },
    components: [...components.values()].sort((left, right) =>
      left["bom-ref"].localeCompare(right["bom-ref"]),
    ),
  };
  const sbomPath = path.join(artifactRoot, "sbom.cdx.json");
  await writeFile(sbomPath, `${JSON.stringify(sbom, null, 2)}\n`, "utf8");
  return { sbom, sbomPath };
}

async function writeArchiveSBOM({ archivePath, sbom }) {
  const bytes = await readFile(archivePath);
  const archiveName = path.basename(archivePath);
  const digest = createHash("sha256").update(bytes).digest("hex");
  const archiveSBOM = structuredClone(sbom);
  archiveSBOM.metadata.properties = [
    ...(archiveSBOM.metadata.properties ?? []),
    { name: "service-lasso:archive-name", value: archiveName },
    { name: "service-lasso:archive-sha256", value: digest },
  ];
  const sbomPath = `${archivePath}.cdx.json`;
  await writeFile(
    sbomPath,
    `${JSON.stringify(archiveSBOM, null, 2)}\n`,
    "utf8",
  );
  return { archiveName, archivePath, sbomPath, sha256: digest };
}

function relativizeBundledPath(serviceRoot, candidate) {
  if (!candidate || !path.isAbsolute(candidate)) {
    return candidate;
  }

  const relativePath = path.relative(serviceRoot, candidate);
  if (
    !relativePath ||
    relativePath.startsWith("..") ||
    path.isAbsolute(relativePath)
  ) {
    return candidate;
  }

  return relativePath.split(path.sep).join("/");
}

async function rewriteInstallStateWithRelativeArtifactPaths(serviceRoot) {
  const installPath = path.join(serviceRoot, ".state", "install.json");
  const payload = JSON.parse(await readFile(installPath, "utf8"));
  if (!payload.artifact) {
    return;
  }

  payload.artifact.archivePath = relativizeBundledPath(
    serviceRoot,
    payload.artifact.archivePath ?? null,
  );
  payload.artifact.extractedPath = relativizeBundledPath(
    serviceRoot,
    payload.artifact.extractedPath ?? null,
  );
  await writeFile(installPath, `${JSON.stringify(payload, null, 2)}\n`, "utf8");
}

async function acquireBundledServices({
  repoRoot,
  artifactRoot,
  serviceIds = DEFAULT_BUNDLED_SERVICE_IDS,
  releaseMetadataToken,
}) {
  const [
    { discoverServices },
    { rehydrateDiscoveredServices },
    { DependencyGraph, createServiceRegistry },
    { installService },
    { writeServiceState },
    { resetLifecycleState },
  ] = await Promise.all([
    import(
      pathToFileURL(
        path.join(
          repoRoot,
          "dist",
          "runtime",
          "discovery",
          "discoverServices.js",
        ),
      ).href
    ),
    import(
      pathToFileURL(
        path.join(repoRoot, "dist", "runtime", "state", "rehydrate.js"),
      ).href
    ),
    import(
      pathToFileURL(
        path.join(repoRoot, "dist", "runtime", "manager", "DependencyGraph.js"),
      ).href
    ),
    import(
      pathToFileURL(
        path.join(repoRoot, "dist", "runtime", "lifecycle", "actions.js"),
      ).href
    ),
    import(
      pathToFileURL(
        path.join(repoRoot, "dist", "runtime", "state", "writeState.js"),
      ).href
    ),
    import(
      pathToFileURL(
        path.join(repoRoot, "dist", "runtime", "lifecycle", "store.js"),
      ).href
    ),
  ]);
  const servicesRoot = path.join(artifactRoot, "services");
  const requested = new Set(serviceIds);

  resetLifecycleState();
  const discovered = await discoverServices(servicesRoot);
  await rehydrateDiscoveredServices(discovered);
  const registry = createServiceRegistry(discovered);
  const available = new Set(
    registry.list().map((service) => service.manifest.id),
  );

  for (const serviceId of serviceIds) {
    if (!available.has(serviceId)) {
      throw new Error(
        `Bundled release requires service "${serviceId}", but it was not discovered.`,
      );
    }
  }

  const serviceOrder = new DependencyGraph(registry)
    .getGlobalStartupOrder()
    .filter((serviceId) => requested.has(serviceId));
  const installed = [];

  for (const serviceId of serviceOrder) {
    const service = registry.getById(serviceId);
    if (!service) {
      throw new Error(
        `Bundled release internal error: service "${serviceId}" disappeared after ordering.`,
      );
    }

    const result = await installService(service, registry, { releaseMetadataToken });
    await writeServiceState(service, result.state);
    await rewriteInstallStateWithRelativeArtifactPaths(service.serviceRoot);
    installed.push({
      id: serviceId,
      version: service.manifest.version ?? null,
      artifactRepo: service.manifest.artifact?.source?.repo ?? null,
      artifactTag: result.state.installArtifacts.artifact?.tag ?? null,
      assetName: result.state.installArtifacts.artifact?.assetName ?? null,
    });
  }

  resetLifecycleState();
  return installed;
}

export function runCommand(command, args, options = {}) {
  return new Promise((resolve, reject) => {
    const { resourceObservation, ...spawnOptions } = options;
    const observeResource = status => { try { resourceObservation?.record(status); } catch { /* Preserve original command result. */ } };
    observeResource("creation_attempted");
    let child;
    try { child = spawn(command, args, {
      stdio: ["ignore", "pipe", "pipe"],
      ...spawnOptions,
      shell: false,
      windowsVerbatimArguments: false,
    }); } catch (error) { observeResource("creation_rejected"); reject(error); return; }
    observeResource("created");

    let stdout = "";
    let stderr = "";

    child.stdout?.on("data", (chunk) => {
      stdout += chunk.toString();
    });

    child.stderr?.on("data", (chunk) => {
      stderr += chunk.toString();
    });

    child.on("error", error => { observeResource("creation_rejected"); reject(error); });
    child.on("exit", () => observeResource("exit_observed"));
    child.on("close", (code) => {
      observeResource("close_observed");
      if (code === 0) {
        resolve({ stdout, stderr });
        return;
      }

      reject(
        new Error(
          `${command} ${args.join(" ")} failed with exit code ${code}\nstdout:\n${stdout}\nstderr:\n${stderr}`,
        ),
      );
    });
  });
}

export function runNpmCommand(args, options = {}) {
  const descriptor = getNpmCommand(args);
  return runCommand(descriptor.command, descriptor.args, options);
}

export async function createReleaseArchive(
  outputRoot,
  artifactName,
  archiveName = `${artifactName}.tar.gz`,
) {
  const archivePath = path.join(outputRoot, archiveName);
  await rm(archivePath, { force: true });
  await runCommand("tar", [
    "-czf",
    archivePath,
    "-C",
    outputRoot,
    artifactName,
  ]);
  return archivePath;
}

export async function createReleaseZipArchive(
  outputRoot,
  artifactName,
  archiveName = `${artifactName}.zip`,
) {
  const archivePath = path.join(outputRoot, archiveName);
  const artifactRoot = path.join(outputRoot, artifactName);
  await rm(archivePath, { force: true });

  const archive = new ZipArchive();
  const topLevelEntries = await readdir(artifactRoot, { withFileTypes: true });
  for (const entry of topLevelEntries.sort((left, right) =>
    left.name.localeCompare(right.name),
  )) {
    const sourcePath = path.join(artifactRoot, entry.name);
    const zipPath = `${artifactName}/${entry.name}`;

    if (entry.isDirectory()) {
      // Use a separate walk for each canonical top-level tree. npm workspaces
      // create links under node_modules that can resolve back into packages/;
      // one whole-root archive walk de-duplicates those realpaths and can omit
      // the later canonical directory contents from the ZIP.
      await addLocalFolderToArchive(archive, sourcePath, zipPath);
      continue;
    }

    if (entry.isFile()) {
      await addLocalFileToArchive(archive, sourcePath, artifactName);
      continue;
    }

    throw new Error(
      `Unsupported top-level release artifact entry: ${entry.name}`,
    );
  }
  await archive.writeZip(archivePath);

  return archivePath;
}

export async function verifyReleaseZipArchive({ archivePath, artifactName, requireCatalog = false, releaseMetadataToken }) {
  const extractionRoot = await mkdtemp(
    path.join(os.tmpdir(), "service-lasso-release-zip-"),
  );

  try {
    await extractZipSafely(archivePath, extractionRoot);
    const extractedRoot = path.join(extractionRoot, artifactName);
    const manifest = JSON.parse(
      await readFile(path.join(extractedRoot, "release-artifact.json"), "utf8"),
    );
    if (manifest.artifactName !== artifactName) {
      throw new Error(
        `Release ZIP manifest artifact ${manifest.artifactName} did not match ${artifactName}.`,
      );
    }
    const verifiedEntrypoints = {};

    for (const [name, relativePath] of Object.entries(
      manifest.entrypoints ?? {},
    )) {
      if (typeof relativePath !== "string" || !relativePath) {
        throw new Error(
          `Release ZIP manifest entrypoint ${name} is not a non-empty relative path.`,
        );
      }

      const entrypointPath = path.resolve(extractedRoot, relativePath);
      const relativeEntrypointPath = path.relative(
        extractedRoot,
        entrypointPath,
      );
      if (
        !relativeEntrypointPath ||
        relativeEntrypointPath === ".." ||
        relativeEntrypointPath.startsWith(`..${path.sep}`) ||
        path.isAbsolute(relativeEntrypointPath)
      ) {
        throw new Error(
          `Release ZIP manifest entrypoint ${name} escapes the artifact root.`,
        );
      }

      const entrypointStat = await stat(entrypointPath);
      if (!entrypointStat.isFile()) {
        throw new Error(
          `Release ZIP manifest entrypoint ${name} is not a regular file.`,
        );
      }
      verifiedEntrypoints[name] = relativePath;
    }

    for (const relativePath of RELEASE_CORE_PACKAGE_FILES) {
      const packageFileStat = await stat(
        path.join(extractedRoot, "packages", "core", relativePath),
      );
      if (!packageFileStat.isFile()) {
        throw new Error(
          `Release ZIP core wrapper path ${relativePath} is not a regular file.`,
        );
      }
    }
    const verifiedOperatorTools = requireCatalog
      ? await verifyOperatorCatalog({ artifactRoot: extractedRoot })
      : manifest.operatorToolsManifest === "operator-tools/manifest.json" ? await verifyRetainedOperatorTools({ artifactRoot: extractedRoot }) : undefined;
    const cli = await runCommand(
      process.execPath,
      [path.join(extractedRoot, manifest.entrypoints.cli), "--help"],
      {
        cwd: extractedRoot,
      },
    );

    return {
      archivePath,
      artifactName,
      manifest,
      verifiedEntrypoints,
      verifiedCorePackageFiles: RELEASE_CORE_PACKAGE_FILES,
      verifiedOperatorTools,
      ...(requireCatalog && process.platform === "win32" ? { stableOperatorVersions: await verifyStableOperatorVersions({ releaseMetadataToken, artifactRoot: extractedRoot }) } : {}),
      cli,
    };
  } finally {
    await rm(extractionRoot, { recursive: true, force: true });
  }
}

export async function extractPlatformReleaseArchive({ archivePath, artifactName, platform }) {
  const extractionRoot = await mkdtemp(path.join(os.tmpdir(), "service-lasso-release-platform-"));
  try {
    if (platform === "win32") await extractZipSafely(archivePath, extractionRoot);
    else await runCommand("tar", ["-xzf", archivePath, "-C", extractionRoot]);
    const extractedRoot = path.join(extractionRoot, artifactName);
    const extractedStat = await stat(extractedRoot);
    if (!extractedStat.isDirectory()) throw new Error("platform release archive did not contain its artifact root");
    return {
      extractionRoot,
      extractedRoot,
      async cleanup() { await rm(extractionRoot, { recursive: true, force: true }); },
    };
  } catch (error) {
    await rm(extractionRoot, { recursive: true, force: true });
    throw error;
  }
}

export async function verifyPlatformReleaseArchive({ archivePath, artifactName, platform, requireCatalog = false, releaseMetadataToken }) {
  const extracted = await stagingStage("archive_unpack", () => extractPlatformReleaseArchive({ archivePath, artifactName, platform }));
  try {
    return {
      archivePath,
      platform,
      ...(await stagingStage("archive_contract", () => verifyArchiveOperatorMetadata({ artifactRoot: extracted.extractedRoot, requireCatalog }))),
      ...(requireCatalog && platform === process.platform ? { stableOperatorVersions: await verifyStableOperatorVersions({ releaseMetadataToken, artifactRoot: extracted.extractedRoot }) } : {}),
    };
  } finally {
    await extracted.cleanup();
  }
}

export async function createPlatformReleaseArchives(outputRoot, artifactName, scope) {
  if (scope) assertScope(scope);
  const archives = [];

  for (const platform of scope ? REQUIRED_GA_PLATFORMS : HISTORICAL_RELEASE_PLATFORMS) {
    const archiveName =
      platform === "win32"
        ? `${artifactName}-${platform}.zip`
        : `${artifactName}-${platform}.tar.gz`;
    const archivePath =
      platform === "win32"
        ? await createReleaseZipArchive(outputRoot, artifactName, archiveName)
        : await createReleaseArchive(outputRoot, artifactName, archiveName);

    archives.push({ platform, archiveName, archivePath });
  }

  return archives;
}

export async function stageReleaseArtifact({
  repoRoot,
  outputRoot = path.join(repoRoot, "artifacts"),
  version,
  releaseMetadataToken,
  scope,
} = {}) {
  if (scope) assertScope(scope);
  const metadataToken = releaseMetadataToken ?? consumeReleaseMetadataToken();
  const resolvedVersion = version ?? (await getReleaseVersion(repoRoot));
  const artifactName = getArtifactName(resolvedVersion);
  const artifactRoot = path.join(outputRoot, artifactName);

  await stagingStage("release_build", () => ensureBuildOutput(repoRoot));
  await rm(artifactRoot, { recursive: true, force: true });
  await mkdir(outputRoot, { recursive: true });

  for (const relativePath of RELEASE_FILES) {
    await stagingStage("release_files", () => copyReleasePath(repoRoot, artifactRoot, relativePath));
  }

  await stagingStage("release_dependencies", () => runNpmCommand(["install", "--omit=dev"], {
    cwd: artifactRoot,
  }));
  if (scope) await stageOperatorTools({ repoRoot, artifactRoot, releaseMetadataToken: metadataToken, scope });
  else await stagingStage("operator_catalog", () => stageOperatorCatalog({ repoRoot, artifactRoot }));
  await stagingStage("release_stage", () => stagePtyHelpers({ artifactRoot, token: metadataToken }));

  const manifest = await stagingStage("release_manifest", () => writeReleaseManifest({
    repoRoot,
    artifactRoot,
    artifactName,
    version: resolvedVersion,
    shippedFiles: [...RELEASE_FILES, "node_modules", ...(scope ? ["operator-tools"] : OPERATOR_CATALOG_FILES), "native", "sbom.cdx.json"],
    operatorTools: Boolean(scope),
  }));
  const { sbom } = await stagingStage("release_sbom", () => writeArtifactSBOM({
    artifactRoot,
    artifactName,
    version: resolvedVersion,
    artifactKind: manifest.artifactKind,
  }));
  const archivePath = await stagingStage("archive_create", () => createReleaseArchive(outputRoot, artifactName));
  const platformArchives = await stagingStage("archive_create", () => createPlatformReleaseArchives(
    outputRoot,
    artifactName,
    scope,
  ));
  const archiveSBOMs = await Promise.all(
    [
      archivePath,
      ...platformArchives.map((archive) => archive.archivePath),
    ].map((candidate) => stagingStage("archive_sbom", () => writeArchiveSBOM({ archivePath: candidate, sbom }))),
  );

  return {
    artifactName,
    artifactRoot,
    archivePath,
    platformArchives,
    archiveSBOMs,
    manifest,
  };
}

export async function stageBundledReleaseArtifact({
  repoRoot,
  outputRoot = path.join(repoRoot, "artifacts"),
  version,
  serviceIds = DEFAULT_BUNDLED_SERVICE_IDS,
  releaseMetadataToken,
  scope,
} = {}) {
  if (scope) assertScope(scope);
  if (!scope && serviceIds.some(id => id === "@cli" || id === "@tui")) throw new Error("ordinary bundled archives keep operator clients on demand; client pre-acquisition is prohibited");
  const metadataToken = releaseMetadataToken ?? consumeReleaseMetadataToken();
  const resolvedVersion = version ?? (await getReleaseVersion(repoRoot));
  const artifactName = getBundledArtifactName(resolvedVersion);
  const artifactRoot = path.join(outputRoot, artifactName);

  await stagingStage("release_build", () => ensureBuildOutput(repoRoot));
  await rm(artifactRoot, { recursive: true, force: true });
  await mkdir(outputRoot, { recursive: true });

  for (const relativePath of [...RELEASE_FILES, "services"]) {
    await stagingStage("release_files", () => copyReleasePath(repoRoot, artifactRoot, relativePath));
  }

  await stagingStage("release_dependencies", () => runNpmCommand(["install", "--omit=dev"], {
    cwd: artifactRoot,
  }));

  if (scope) await stageOperatorTools({ repoRoot, artifactRoot, releaseMetadataToken: metadataToken, scope });
  else await stagingStage("operator_catalog", () => stageOperatorCatalog({ repoRoot, artifactRoot }));
  await stagingStage("release_stage", () => stagePtyHelpers({ artifactRoot, token: metadataToken }));

  const bundledServices = await acquireBundledServices({
    repoRoot,
    artifactRoot,
    serviceIds,
    releaseMetadataToken: metadataToken,
  });
  const manifest = await stagingStage("release_manifest", () => writeReleaseManifest({
    repoRoot,
    artifactRoot,
    artifactName,
    version: resolvedVersion,
    artifactKind: "bundled-runtime",
    shippedFiles: [
      ...RELEASE_FILES,
      "services",
      "node_modules",
      ...(scope ? ["operator-tools"] : []),
      "native",
      "sbom.cdx.json",
    ],
    runtimeRoots: {
      servicesRoot: "./services",
      workspaceRoot: "provided by the operator/consumer at runtime",
    },
    bundledServices,
    operatorTools: Boolean(scope),
    notes: [
      "This artifact is a runnable Service Lasso runtime with the checked-in baseline services folder included.",
      "Baseline service release archives are already acquired under each service .state folder, so startup does not need to download them again.",
      "Persisted artifact paths are stored relative to each service root and are resolved when the artifact is extracted elsewhere.",
      "Run with --services-root ./services from the extracted artifact root, and provide a workspace root for runtime state outside service manifests.",
    ],
  }));
  const { sbom } = await stagingStage("release_sbom", () => writeArtifactSBOM({
    artifactRoot,
    artifactName,
    version: resolvedVersion,
    artifactKind: manifest.artifactKind,
  }));
  const archivePath = await stagingStage("archive_create", () => createReleaseArchive(outputRoot, artifactName));
  const platformArchives = await stagingStage("archive_create", () => createPlatformReleaseArchives(
    outputRoot,
    artifactName,
    scope,
  ));
  const archiveSBOMs = await Promise.all(
    [
      archivePath,
      ...platformArchives.map((archive) => archive.archivePath),
    ].map((candidate) => stagingStage("archive_sbom", () => writeArchiveSBOM({ archivePath: candidate, sbom }))),
  );

  return {
    artifactName,
    artifactRoot,
    archivePath,
    platformArchives,
    archiveSBOMs,
    manifest,
  };
}

export async function verifyStagedArtifact({
  repoRoot,
  releaseMetadataToken,
  artifactRoot,
  archivePath,
  version,
  bootPort = 18181,
  bootTimeoutMs = 60_000,
  scope,
} = {}) {
  const resolvedVersion = version ?? (await getReleaseVersion(repoRoot));
  const artifactName = getArtifactName(resolvedVersion);
  const stagedRoot =
    artifactRoot ?? path.join(repoRoot, "artifacts", artifactName);
  const stagedArchivePath =
    archivePath ?? path.join(repoRoot, "artifacts", `${artifactName}.tar.gz`);

  await stagingAssertionAsync("archive_present", () => stat(stagedArchivePath));
  await stagingAssertionAsync("archive_manifest_present", () => stat(path.join(stagedRoot, "release-artifact.json")));
  await stagingAssertionAsync("archive_runtime_entry", () => stat(path.join(stagedRoot, "dist", "index.js")));
  await stagingAssertionAsync("archive_core_entry", () => stat(path.join(stagedRoot, "packages", "core", "index.js")));
  await stagingAssertionAsync("archive_core_cli", () => stat(path.join(stagedRoot, "packages", "core", "cli.js")));
  if (scope) {
    assertScope(scope);
    if ((await verifyRetainedOperatorTools({ artifactRoot: stagedRoot, requireProtected: true })).manifest.schemaVersion !== "service-lasso.operator-tools.v3") throw new Error("scoped staged release operator3 required");
  }

  const zipVerification = await stagingStage("archive_contract", () => verifyReleaseZipArchive({
    archivePath: path.join(
      path.dirname(stagedArchivePath),
      `${artifactName}-win32.zip`,
    ),
    artifactName,
    requireCatalog: !scope, releaseMetadataToken,
  }));

  const platformArchiveVerifications = await Promise.all(
    (scope ? (assertScope(scope), REQUIRED_GA_PLATFORMS) : HISTORICAL_RELEASE_PLATFORMS).filter((platform) => platform !== "win32").map((platform) => verifyPlatformReleaseArchive({
      archivePath: path.join(path.dirname(stagedArchivePath), `${artifactName}-${platform}.tar.gz`),
      artifactName,
      platform,
      requireCatalog: !scope, releaseMetadataToken,
    })),
  );

  const coreModule = await import(
    pathToFileURL(path.join(stagedRoot, "packages", "core", "index.js")).href
  );
  if (typeof coreModule.createRuntime !== "function") {
    throw new Error("staged core wrapper does not expose createRuntime()");
  }

  const bootWorkspaceRoot = await mkdtemp(
    path.join(os.tmpdir(), "service-lasso-release-workspace-"),
  );
  const bootLogNeedle = "[service-lasso] core API spine started";
  const child = spawn(
    process.execPath,
    // Qualification only verifies that the packaged API can boot.  Keep the
    // service catalog out of this disposable probe: normal product startup
    // intentionally autostarts services, while --noautostart is the supported
    // explicit opt-out for constrained environments.
    [path.join(stagedRoot, "dist", "index.js"), "--noautostart"],
    {
      cwd: stagedRoot,
      env: {
        ...process.env,
        SERVICE_LASSO_PORT: String(bootPort),
        SERVICE_LASSO_SERVICES_ROOT: path.join(repoRoot, "services"),
        SERVICE_LASSO_WORKSPACE_ROOT: bootWorkspaceRoot,
      },
      stdio: ["ignore", "pipe", "pipe"],
    },
  );

  try {
    const booted = await stagingStage("runtime_boot", () => new Promise((resolve, reject) => {
      const timeout = setTimeout(() => {
        reject(
          new Error(
            `staged runtime did not boot within ${bootTimeoutMs} milliseconds`,
          ),
        );
      }, bootTimeoutMs);

      let stdout = "";
      let stderr = "";

      child.stdout?.on("data", (chunk) => {
        stdout += chunk.toString();
        if (stdout.includes(bootLogNeedle)) {
          clearTimeout(timeout);
          resolve({ stdout, stderr });
        }
      });

      child.stderr?.on("data", (chunk) => {
        stderr += chunk.toString();
      });

      child.on("error", (error) => {
        clearTimeout(timeout);
        reject(error);
      });

      child.on("close", (code) => {
        clearTimeout(timeout);
        reject(
          new Error(
            `staged runtime exited before boot completed with code ${code}`,
          ),
        );
      });
    }));

    const healthResponse = await stagingStage("runtime_health", () => fetch(
      `http://127.0.0.1:${bootPort}/api/health`,
    ));
    const health = await stagingStage("runtime_health", () => healthResponse.json());
    if (health?.api?.version !== resolvedVersion) {
      throw stagingViolation("runtime_health_version", new Error(
        `staged runtime health version ${health?.api?.version} did not match ${resolvedVersion}.`,
      ));
    }

    child.kill("SIGTERM");
    await stagingStage("runtime_close", () => new Promise((resolve) => child.once("close", resolve)));

    return {
      artifactName,
      stagedRoot,
      stagedArchivePath,
      booted,
      health,
      zipVerification,
      platformArchiveVerifications,
    };
  } finally {
    child.kill("SIGTERM");
    await rm(bootWorkspaceRoot, { recursive: true, force: true });
  }
}

export async function verifyBundledStagedArtifact({
  repoRoot,
  releaseMetadataToken,
  artifactRoot,
  archivePath,
  version,
  serviceIds = DEFAULT_BUNDLED_SERVICE_IDS,
  scope,
} = {}) {
  const resolvedVersion = version ?? (await getReleaseVersion(repoRoot));
  const artifactName = getBundledArtifactName(resolvedVersion);
  const stagedRoot =
    artifactRoot ?? path.join(repoRoot, "artifacts", artifactName);
  const stagedArchivePath =
    archivePath ?? path.join(repoRoot, "artifacts", `${artifactName}.tar.gz`);

  await stagingAssertionAsync("archive_present", () => stat(stagedArchivePath));
  if (scope) {
    assertScope(scope);
    if ((await verifyRetainedOperatorTools({ artifactRoot: stagedRoot, requireProtected: true })).manifest.schemaVersion !== "service-lasso.operator-tools.v3") throw new Error("scoped bundled release operator3 required");
  }
  const manifest = await stagingStage("archive_contract", async () => JSON.parse(
    await readFile(path.join(stagedRoot, "release-artifact.json"), "utf8"),
  ));
  if (manifest.artifactKind !== "bundled-runtime") {
    throw stagingViolation("bundled_manifest_kind", new Error(
      `bundled artifact kind ${manifest.artifactKind} did not match bundled-runtime.`,
    ));
  }

  const [
    { discoverServices },
    { rehydrateDiscoveredServices },
    { getLifecycleState, resetLifecycleState },
  ] = await Promise.all([
    import(
      pathToFileURL(
        path.join(
          stagedRoot,
          "dist",
          "runtime",
          "discovery",
          "discoverServices.js",
        ),
      ).href
    ),
    import(
      pathToFileURL(
        path.join(stagedRoot, "dist", "runtime", "state", "rehydrate.js"),
      ).href
    ),
    import(
      pathToFileURL(
        path.join(stagedRoot, "dist", "runtime", "lifecycle", "store.js"),
      ).href
    ),
  ]);

  resetLifecycleState();
  const servicesRoot = path.join(stagedRoot, "services");
  const discovered = await stagingStage("bundled_discovery", () => discoverServices(servicesRoot));
  await stagingStage("bundled_discovery", () => rehydrateDiscoveredServices(discovered));

  for (const serviceId of serviceIds) {
    const service = discovered.find(
      (candidate) => candidate.manifest.id === serviceId,
    );
    if (!service) {
      throw new Error(`bundled service "${serviceId}" was not discovered.`);
    }

    const state = getLifecycleState(serviceId);
    if (
      !state.installed ||
      !state.installArtifacts.artifact?.archivePath ||
      !state.installArtifacts.artifact?.extractedPath
    ) {
      throw new Error(`bundled service "${serviceId}" was not pre-acquired.`);
    }

    await stat(state.installArtifacts.artifact.archivePath);
    await stat(state.installArtifacts.artifact.extractedPath);
    if (!path.isAbsolute(state.installArtifacts.artifact.archivePath)) {
      throw new Error(
        `bundled service "${serviceId}" archive path did not rehydrate to an absolute path.`,
      );
    }
  }

  resetLifecycleState();
  let stableOperatorVersions;
  if (!scope) {
    await verifyOperatorCatalog({ artifactRoot: stagedRoot });
    const verifications = await Promise.all(HISTORICAL_RELEASE_PLATFORMS.map(platform => verifyPlatformReleaseArchive({
      archivePath: path.join(path.dirname(stagedArchivePath), `${artifactName}-${platform}.${platform === "win32" ? "zip" : "tar.gz"}`),
      artifactName, platform, requireCatalog: true, releaseMetadataToken,
    })));
    stableOperatorVersions = verifications.find(row => row.platform === process.platform)?.stableOperatorVersions;
    if (!Array.isArray(stableOperatorVersions) || stableOperatorVersions.length !== 2) throw stagingViolation("bundled_versions_complete", new Error("bundled stable GA native version proof is incomplete"));
  }
  return {
    artifactName,
    stagedRoot,
    stagedArchivePath,
    manifest,
    stableOperatorVersions,
  };
}

export async function createTemporaryOutputRoot(
  prefix = "service-lasso-release-",
) {
  return mkdtemp(path.join(os.tmpdir(), prefix));
}

export const OPERATOR_CATALOG_FILES = ["services/@cli/service.json", "services/@tui/service.json"];

export async function stageOperatorCatalog({ repoRoot, artifactRoot }) {
  // Bundled staging copies the baseline services tree first. Client payloads must
  // never leak from a developer's acquired service state into the outer archive.
  for (const id of ["@cli", "@tui"]) {
    await rm(path.join(artifactRoot, "services", id), { recursive: true, force: true });
  }
  for (const relativePath of OPERATOR_CATALOG_FILES) await copyReleasePath(repoRoot, artifactRoot, relativePath);
  return verifyOperatorCatalog({ artifactRoot, repoRoot });
}

export async function verifyOperatorCatalog({ artifactRoot, repoRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..") }) {
  // A retained receipt belongs to the separate historical/scoped contract.
  if (await lstat(path.join(artifactRoot, "operator-tools")).then(() => true, error => { if (error.code === "ENOENT") return false; throw error; })) throw new Error("ordinary archive must not embed operator-tools");
  if (!(await lstat(path.join(artifactRoot, "services"))).isDirectory()) throw new Error("catalog services must be a regular directory");
  const providers = [];
  for (const id of ["@cli", "@tui"]) {
    const root = path.join(artifactRoot, "services", id);
    if (!(await lstat(root)).isDirectory() || !(await lstat(path.join(root, "service.json"))).isFile()) throw new Error("catalog metadata must be regular files and directories");
    const entries = await readdir(root);
    if (entries.length !== 1 || entries[0] !== "service.json") throw new Error(`ordinary archive provider ${id} must contain metadata only`);
    const metadata = await readFile(path.join(root, "service.json"));
    const canonical = await readFile(path.join(repoRoot, "services", id, "service.json"));
    if (!metadata.equals(canonical)) throw new Error("ordinary catalog metadata differs from source pins");
    const manifest = JSON.parse(metadata.toString("utf8"));
    if (manifest.artifact.kind !== "archive" || manifest.actions || manifest.install || manifest.config || Object.values(manifest.artifact.platforms).some(row => !Array.isArray(row.args) || row.args.length !== 0)) throw new Error("ordinary catalog provider execution definition differs");
    providers.push(manifest);
  }
  await assertStableProviderPins(artifactRoot);
  return { catalogFiles: OPERATOR_CATALOG_FILES, providers };
}

async function verifyArchiveOperatorMetadata({ artifactRoot, requireCatalog }) {
  if (requireCatalog) return verifyOperatorCatalog({ artifactRoot });
  return verifyRetainedOperatorTools({ artifactRoot });
}

// Install through the extracted Core's existing provider flow. The caller owns
// the extracted root, including its newly acquired .state, through settlement.
export async function installCatalogOperator({ artifactRoot, id, releaseMetadataToken }) {
  const load = relative => import(pathToFileURL(path.join(artifactRoot, "dist", "runtime", relative)).href);
  const [{ discoverServices }, { createServiceRegistry }, { installService }, { resetLifecycleState }] = await Promise.all([
    load("discovery/discoverServices.js"), load("manager/DependencyGraph.js"), load("lifecycle/actions.js"), load("lifecycle/store.js"),
  ]);
  const services = await stagingStage("catalog_discovery", () => discoverServices(path.join(artifactRoot, "services")));
  const service = services.find(row => row.manifest.id === id);
  if (!service) throw stagingViolation("client_present", new Error(`catalog provider ${id} was not discovered`));
  const registry = createServiceRegistry(services);
  resetLifecycleState();
  try {
    const first = await stagingStage("native_install", () => installService(service, registry, { releaseMetadataToken, workspaceRoot: path.join(artifactRoot, ".qualification-workspace") }));
    if (!first.ok) throw stagingViolation("client_first_ok", new Error("catalog provider install failed"));
    const installed = first.state.installArtifacts.artifact;
    if (!installed?.checksum || installed.checksum.expected !== installed.checksum.actual) throw stagingViolation("client_checksum", new Error("catalog provider checksum proof absent"));
    const definition = service.manifest.artifact.platforms[`${process.platform}-${process.arch}`];
    const archiveDigest = createHash("sha256").update(await readFile(installed.archivePath)).digest("hex");
    if (archiveDigest !== definition.sha256 || installed.checksum.actual !== definition.sha256) throw stagingViolation("client_archive_pin", new Error("catalog installed archive differs from platform pin"));
    const before = await stat(installed.archivePath);
    // Checksum asset discovery still resolves metadata on a warm archive.
    const second = await stagingStage("native_reuse", () => installService(service, registry, { releaseMetadataToken, workspaceRoot: path.join(artifactRoot, ".qualification-workspace") }));
    if (!second.ok) throw stagingViolation("client_reuse_ok", new Error("catalog provider repeat install failed"));
    const reused = second.state.installArtifacts.artifact;
    const after = await stat(reused.archivePath);
    if (installed.archivePath !== reused.archivePath || before.mtimeMs !== after.mtimeMs || before.ino !== after.ino || reused.checksum.actual !== installed.checksum.actual) throw stagingViolation("client_reuse_identity", new Error("catalog provider archive was not reused"));
    const executable = path.resolve(installed.extractedPath, installed.command);
    if (!executable.startsWith(`${path.resolve(installed.extractedPath)}${path.sep}`)) throw stagingViolation("client_command_within_root", new Error("catalog command escapes installed provider"));
    return { executable, manifest: service.manifest, artifact: installed, reused: true };
  } finally { resetLifecycleState(); }
}

export async function verifyStableOperatorVersions({ artifactRoot, releaseMetadataToken }) {
  const result = [];
  for (const [id, pin] of [["@cli", CURRENT_CLI_RELEASE], ["@tui", CURRENT_TUI_RELEASE]]) {
    const installed = await stagingStage("native_install", () => installCatalogOperator({ artifactRoot, id, releaseMetadataToken }));
    const version = (await stagingStage("native_execution", () => runCommand(installed.executable, ["--version"], { cwd: installed.artifact.extractedPath }))).stdout.trim();
    const expected = id === "@tui" ? `${pin.version} ${pin.targetCommit}` : pin.version;
    if (version !== expected) throw stagingViolation("client_version_matches", new Error("catalog native executable version differs from source pin"));
    result.push({ command: id === "@cli" ? "service-lassoctl" : "service-lasso-tui", platform: `${process.platform}-${process.arch}`, version, targetCommit: pin.targetCommit,
      archiveSha256: installed.artifact.checksum.actual, executableSha256: createHash("sha256").update(await readFile(installed.executable)).digest("hex"), reused: installed.reused });
  }
  return result;
}
