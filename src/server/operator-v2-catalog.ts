import { createHash, randomUUID } from "node:crypto";
import { lstat, readdir, rm } from "node:fs/promises";
import path from "node:path";
import { listServiceCatalogPackages } from "../runtime/catalog/service-catalog.js";
import {
  inspectCatalogArchive,
  installServiceCatalogSelections,
  type CatalogArchiveBinding,
} from "../runtime/catalog/service-install.js";
import { discoverServices } from "../runtime/discovery/discoverServices.js";
import { readPrivateJson, writePrivateJson } from "../runtime/security/private-json.js";
import type { McpGuardedActionFacade } from "../runtime/operator/mcp-guarded-actions.js";
import { projectionSource, publicProjectionText } from "./operator-v2-projections.js";
import { ApiError } from "./errors.js";

import type { McpHttpAuthorization } from "../runtime/operator/mcp-auth.js";
import type { McpOperationService } from "../runtime/operator/mcp-operations.js";
import {
  assertMcpGuardedActionAuthorization,
  guardedActionExecutionId,
  invokeMcpGuardedAction,
  preflightMcpGuardedActionExecution,
  readGuardedConfirmationPlan,
} from "../runtime/operator/mcp-guarded-actions.js";
import { operatorV2MutationRequestFingerprint } from "./operator-v2-fleet.js";
import { buildOperatorV2Operation } from "./operator-v2.js";

export interface OperatorV2CatalogContext {
  workspaceRoot: string;
  servicesRoot: string;
  generation: string;
  catalogUrl?: string;
  githubApiBaseUrl?: string;
}
interface StoredPreview {
  version: 1;
  context: string;
  archive: CatalogArchiveBinding;
  expiresAt: string;
}
const digest = (value: unknown) => createHash("sha256").update(JSON.stringify(value)).digest("hex");
const contextDigest = (context: OperatorV2CatalogContext) =>
  digest({
    ...context,
    workspaceRoot: path.resolve(context.workspaceRoot),
    servicesRoot: path.resolve(context.servicesRoot),
  });
function previewPath(context: OperatorV2CatalogContext, id: string) {
  if (!/^catalog-[a-f0-9-]{36}$/.test(id))
    throw new ApiError("invalid_request", 400, "Invalid catalog preview identity.");
  return path.join(context.workspaceRoot, ".service-lasso", "operator-v2", "catalog", `${id}.json`);
}
async function destinationAvailable(context: OperatorV2CatalogContext, id: string) {
  if (!/^@?[A-Za-z0-9][A-Za-z0-9._-]{0,127}$/.test(id) || [".", ".."].includes(id)) return false;
  try {
    const root = await lstat(context.servicesRoot);
    if (!root.isDirectory() || root.isSymbolicLink()) return false;
  } catch (error) {
    if ((error as NodeJS.ErrnoException).code !== "ENOENT") throw error;
  }
  try {
    await lstat(path.join(context.servicesRoot, id));
    return false;
  } catch (error) {
    if ((error as NodeJS.ErrnoException).code === "ENOENT") return true;
    throw error;
  }
}
export async function listOperatorV2Catalog(context: OperatorV2CatalogContext) {
  const [{ catalog }, installed] = await Promise.all([
    listServiceCatalogPackages({ ...context, publicOnly: true }),
    discoverServices(context.servicesRoot),
  ]);
  return await Promise.all(
    catalog.packages
      .filter((pack) => pack.approved)
      .map(async (pack) => {
        if (!/^@?[A-Za-z0-9][A-Za-z0-9._-]{0,127}$/.test(pack.packageId))
          throw new ApiError("source_unavailable", 503, "Catalog identity is unavailable.");
        const provenance = (await readPrivateJson(
          context.workspaceRoot,
          path.join(
            context.workspaceRoot,
            ".service-lasso",
            "operator-v2",
            "catalog-installed",
            `${digest(pack.packageId)}.json`,
          ),
        )) as { serviceId?: string } | null;
        const repo = `${pack.repository.owner}/${pack.repository.name}`;
        const fromRepository = installed.filter((item) => item.catalogProvenance.repo === repo);
        const service =
          installed.find((item) => item.manifest.id === (provenance?.serviceId ?? pack.packageId)) ??
          (fromRepository.length === 1 ? fromRepository[0] : undefined);
        return {
          rowId: pack.packageId,
          packageId: pack.packageId,
          displayName: publicProjectionText(pack.displayName, 256),
          category: publicProjectionText(pack.category, 128),
          approved: true,
          installed: Boolean(service),
          serviceId: service?.manifest.id ?? null,
          installedVersion: service?.manifest.version
            ? publicProjectionText(service.manifest.version, 128)
            : null,
        };
      }),
  );
}
function bind(context: OperatorV2CatalogContext, previewId: string, stored: StoredPreview, actor?: string) {
  const archive = stored.archive;
  const revision = `catalog-${digest({ context: stored.context, archive })}`;
  const facade: McpGuardedActionFacade = {
    async preflight(action, parameters) {
      if (
        action !== "service_install" ||
        parameters.serviceId !== previewId ||
        Object.keys(parameters).some((key) => key !== "serviceId") ||
        stored.context !== contextDigest(context) ||
        Date.parse(stored.expiresAt) <= Date.now()
      )
        throw new ApiError("binding_stale", 409, "Catalog preview is stale.");
      const executable = await destinationAvailable(context, archive.serviceId);
      return {
        action,
        targets: [archive.serviceId],
        effects: ["catalog_install"],
        executable,
        skippedReason: executable ? null : "destination_conflict",
        revision,
        contextRevision: revision,
      };
    },
    async execute(action, parameters, approved) {
      const current = await facade.preflight(action, parameters);
      if (JSON.stringify(current) !== JSON.stringify(approved) || !current.executable)
        throw new ApiError("binding_stale", 409, "Catalog install context changed.");
      const result = await installServiceCatalogSelections({
        ...context,
        actor,
        request: { packageId: archive.packageId, version: archive.version, assetName: archive.assetName },
        pinnedArchive: archive,
      });
      const ok = result.install.ok;
      if (ok)
        await writePrivateJson(
          context.workspaceRoot,
          path.join(
            context.workspaceRoot,
            ".service-lasso",
            "operator-v2",
            "catalog-installed",
            `${digest(archive.packageId)}.json`,
          ),
          { serviceId: archive.serviceId },
        );
      return {
        ok,
        status: ok ? "succeeded" : "failed",
        targets: [archive.serviceId],
        effects: ["catalog_install"],
        summary: ok ? "Catalog service installed." : "Catalog installation failed.",
        resultingState: [{ serviceId: archive.serviceId, installed: ok, configured: false, running: false }],
      };
    },
  };
  return {
    previewId,
    parameters: { serviceId: previewId },
    revision,
    facade,
    selection: {
      packageId: archive.packageId,
      version: publicProjectionText(archive.version, 128),
      assetName: archive.assetName,
      source: archive.sourceRepository,
      sha256: archive.sha256,
      serviceId: archive.serviceId,
      serviceVersion: publicProjectionText(archive.serviceVersion, 128),
    },
    expiresAt: stored.expiresAt,
  };
}
export async function prepareOperatorV2CatalogInstall(
  context: OperatorV2CatalogContext,
  selection: { packageId: string; version?: string; assetName?: string },
  persist = true,
) {
  const archive = await projectionSource(
    inspectCatalogArchive(selection.packageId, { ...context, ...selection }),
  );
  if (!/^[A-Za-z0-9_.-]+\/[A-Za-z0-9_.-]+$/.test(archive.sourceRepository))
    throw new ApiError("source_unavailable", 503, "Catalog release source is invalid.");
  const previewId = `catalog-${randomUUID()}`;
  const stored: StoredPreview = {
    version: 1,
    context: contextDigest(context),
    archive,
    expiresAt: new Date(Date.now() + 300_000).toISOString(),
  };
  if (persist) {
    const directory = path.dirname(previewPath(context, previewId));
    const entries = await readdir(directory).catch((error: NodeJS.ErrnoException) => {
      if (error.code === "ENOENT") return [];
      throw error;
    });
    let active = 0;
    for (const entry of entries) {
      if (!/^catalog-[a-f0-9-]{36}\.json$/.test(entry)) continue;
      const file = path.join(directory, entry);
      const previous = (await readPrivateJson(context.workspaceRoot, file)) as StoredPreview | null;
      if (previous && Date.parse(previous.expiresAt) <= Date.now()) await rm(file);
      else active++;
    }
    if (active >= 64) throw new ApiError("dependency_blocked", 429, "Catalog preview capacity reached.");
    await writePrivateJson(context.workspaceRoot, previewPath(context, previewId), stored);
  }
  return bind(context, previewId, stored);
}
export async function restoreOperatorV2CatalogInstall(
  context: OperatorV2CatalogContext,
  previewId: string,
  actor?: string,
) {
  const stored = (await readPrivateJson(
    context.workspaceRoot,
    previewPath(context, previewId),
  )) as StoredPreview | null;
  if (
    !stored ||
    stored.version !== 1 ||
    stored.context !== contextDigest(context) ||
    !stored.archive ||
    !/^[a-f0-9]{64}$/.test(stored.archive.sha256)
  )
    throw new ApiError("binding_stale", 409, "Catalog preview is unavailable.");
  return bind(context, previewId, stored, actor);
}

export interface OperatorV2CatalogRouteDependencies {
  context: OperatorV2CatalogContext;
  authorization: McpHttpAuthorization;
  operationService: McpOperationService;
  /** Existing service:install permission; confirmed may be true only after server binding validation. */
  enforceInstall: (confirmed: boolean) => void | Promise<void>;
  coordinateInstall: <T>(work: () => Promise<T>) => Promise<T>;
}
function catalogBody(value: unknown, executing: boolean): Record<string, string> {
  if (!value || typeof value !== "object" || Array.isArray(value))
    throw new ApiError("invalid_request", 400, "A catalog install object is required.");
  const body = value as Record<string, unknown>;
  const required = executing
    ? ["planId", "expectedRevision", "idempotencyKey", "confirmationId", "confirmationResponse"]
    : ["expectedRevision"];
  if (
    required.some((key) => typeof body[key] !== "string" || !body[key]) ||
    Object.entries(body).some(
      ([key, value]) => !required.includes(key) || typeof value !== "string" || !value || value.length > 200,
    )
  )
    throw new ApiError("invalid_request", 400, "Invalid catalog install fields.");
  return body as Record<string, string>;
}
/** Transport adapter: the outer server retains authentication, envelopes and paging. */
export async function handleOperatorV2CatalogInstall(
  input: OperatorV2CatalogRouteDependencies & {
    packageId: string;
    mode: "availability" | "preview" | "execute";
    body?: unknown;
  },
) {
  const { context, authorization, operationService } = input;
  if (!/^@?[A-Za-z0-9][A-Za-z0-9._-]{0,127}$/.test(input.packageId))
    throw new ApiError("invalid_request", 400, "Invalid catalog package identity.");
  await input.enforceInstall(false);
  await assertMcpGuardedActionAuthorization({
    workspaceRoot: context.workspaceRoot,
    operatingMode: "guarded",
    authorization,
    action: "service_install",
  });
  if (input.mode === "availability") {
    const prepared = await prepareOperatorV2CatalogInstall(context, { packageId: input.packageId }, false);
    const plan = await prepared.facade.preflight("service_install", prepared.parameters);
    return {
      actionId: "service_install",
      expectedRevision: prepared.revision,
      selection: prepared.selection,
      availability: {
        supported: true,
        available: plan.executable,
        reasonCode: plan.executable ? null : "dependency_blocked",
      },
      confirmationPolicy: "required",
    };
  }
  const executing = input.mode === "execute";
  const body = catalogBody(input.body, executing);
  const requestFingerprint = operatorV2MutationRequestFingerprint(body, authorization, {
    workspaceRoot: path.resolve(context.workspaceRoot),
    servicesRoot: path.resolve(context.servicesRoot),
    serviceId: input.packageId,
  });
  if (executing) {
    const existing = await operationService.findGuardedExecutionClaim({
      authorization,
      action: "service_install",
      requestFingerprint,
      guardedExecutionId: guardedActionExecutionId(
        authorization.actor.actorId,
        authorization.actor.clientId,
        body.idempotencyKey,
      ),
    });
    if (existing) return { kind: "accepted", operation: buildOperatorV2Operation(existing.operation) };
  }
  if (!executing) {
    const prepared = await prepareOperatorV2CatalogInstall(context, { packageId: input.packageId });
    if (body.expectedRevision !== prepared.revision)
      throw new ApiError("revision_conflict", 409, "Catalog archive revision changed.");
    const preview = await invokeMcpGuardedAction({
      workspaceRoot: context.workspaceRoot,
      operatingMode: "guarded",
      authorization,
      facade: prepared.facade,
      action: "service_install",
      parameters: { ...prepared.parameters, execute: false },
    });
    if (!preview.preflight.executable)
      throw new ApiError("dependency_blocked", 422, "Catalog destination is unavailable.");
    return {
      scope: "catalog",
      actionId: "service_install",
      planId: preview.preflight.planId,
      expectedRevision: prepared.revision,
      generation: context.generation,
      selection: prepared.selection,
      targets: preview.preflight.targets,
      effects: ["catalog_install"],
      confirmation: {
        required: true,
        id: preview.confirmation.id,
        phraseKey: preview.confirmation.confirmationPhrase,
        // The confirmation cannot outlive the stored plan it authorizes.
        expiresAt: preview.confirmation.expiresAt !== null
          && Date.parse(preview.confirmation.expiresAt) < Date.parse(prepared.expiresAt)
          ? preview.confirmation.expiresAt : prepared.expiresAt,
      },
      expiresAt: prepared.expiresAt,
    };
  }
  const binding = await readGuardedConfirmationPlan({
    workspaceRoot: context.workspaceRoot,
    authorization,
    action: "service_install",
    confirmationId: body.confirmationId,
    confirmationPhrase: body.confirmationResponse,
    planId: body.planId,
  });
  const prepared = await restoreOperatorV2CatalogInstall(
    context,
    binding.parameters.serviceId ?? "",
    authorization.actor.actorId,
  );
  if (
    prepared.selection.packageId !== input.packageId ||
    prepared.revision !== body.expectedRevision ||
    binding.targets.length !== 1 ||
    binding.targets[0] !== prepared.selection.serviceId
  )
    throw new ApiError("binding_stale", 409, "Catalog preview binding changed.");
  const parameters = {
    ...prepared.parameters,
    execute: true,
    idempotencyKey: body.idempotencyKey,
    confirmationId: body.confirmationId,
    confirmationPhrase: body.confirmationResponse,
  };
  const preflight = await preflightMcpGuardedActionExecution({
    workspaceRoot: context.workspaceRoot,
    operatingMode: "guarded",
    authorization,
    facade: prepared.facade,
    action: "service_install",
    parameters,
    hasDurableClaim: (guardedExecutionId) =>
      operationService.hasGuardedExecutionClaim({ authorization, guardedExecutionId }),
  });
  await input.enforceInstall(true);
  const submission = await operationService.submit({
    authorization,
    action: "service_install",
    targetIds: binding.targets,
    cancellationSupported: false,
    guardedExecutionId: preflight.guardedExecutionId,
    requestFingerprint,
    alwaysAccept: true,
    deduplicateByGuardedExecution: true,
    execute: (signal, reportProgress, correlationId) =>
      input.coordinateInstall(() =>
        invokeMcpGuardedAction({
          workspaceRoot: context.workspaceRoot,
          operatingMode: "guarded",
          authorization,
          facade: prepared.facade,
          action: "service_install",
          parameters,
          signal,
          reportProgress,
          correlationId,
        }),
      ),
  });
  if (submission.kind !== "accepted")
    throw new ApiError("invalid_request", 400, "Catalog operation was not accepted.");
  return { kind: "accepted", operation: buildOperatorV2Operation(submission.payload.operation) };
}
