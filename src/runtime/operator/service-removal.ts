import { createHash } from "node:crypto";
import { lstat, mkdir, mkdtemp, readFile, realpath, rename, rmdir } from "node:fs/promises";
import path from "node:path";
import type { DiscoveredService } from "../../contracts/service.js";
import { REMOVED_SERVICE_CUSTODY_DIRECTORY } from "../discovery/discoverServices.js";
import { hasUnsettledManagedProcess } from "../execution/supervisor.js";
import { hasPendingSupervisionRestart } from "../lifecycle/actions.js";
import { DEFAULT_BASELINE_SERVICE_IDS } from "../cli/bootstrap.js";
import { forgetServiceLifecycleState, getLifecycleState } from "../lifecycle/store.js";
import { readRuntimeEndpointAllocationPlan } from "../ports/allocation.js";
import { readRuntimeInstanceRegistry } from "../instance/registry.js";
import { readStrictProcessOwnershipCustody, withWorkspaceLifecycleLock } from "../process/registry.js";
import { ApiError } from "../../server/errors.js";
import { syncDurableDirectory } from "./remote-service-registration.js";

export const SERVICE_REMOVAL_ACTION = "service_remove_retain_data";
export const serviceRemovalEffects = [
  "remove_service_registration",
  "detach_installed_runtime_artifacts",
  "retain_config_userdata_backups_logs_private_recovery",
] as const;

interface RemovalContext {
  servicesRoot: string;
  workspaceRoot: string;
  generation: string;
  allocationId: string | null;
  service: DiscoveredService;
  definitionRevision: string;
  dependents: readonly string[];
}

type RemovalInspection =
  | { revision: string; reasonCode: null }
  | { revision: null; reasonCode: "service_protected" | "service_running" | "service_has_dependents" | "platform_unsupported" | "source_unavailable" };

function samePath(left: string, right: string): boolean {
  return process.platform === "win32" ? left.toLowerCase() === right.toLowerCase() : left === right;
}

async function checkedDirectory(directory: string) {
  const stat = await lstat(directory, { bigint: true });
  if (!stat.isDirectory() || stat.isSymbolicLink() || !samePath(await realpath(directory), directory)) {
    throw new Error("Unsafe service removal directory.");
  }
  return stat;
}

export async function inspectServiceRemoval(input: RemovalContext): Promise<RemovalInspection> {
  const id = input.service.manifest.id;
  if (id.startsWith("@") || DEFAULT_BASELINE_SERVICE_IDS.some(coreId => coreId === id) || input.service.manifest.role === "provider") return { revision: null, reasonCode: "service_protected" };
  const lifecycle = getLifecycleState(id);
  if (lifecycle.running || lifecycle.runtime.pid !== null || hasUnsettledManagedProcess(id) || hasPendingSupervisionRestart(id)) return { revision: null, reasonCode: "service_running" };
  if (input.dependents.length) return { revision: null, reasonCode: "service_has_dependents" };
  // A same-volume Windows move preserves the original file ACLs. A private
  // parent alone does not restrict access through Windows traverse privileges.
  if (process.platform === "win32") return { revision: null, reasonCode: "platform_unsupported" };
  try {
    const root = path.resolve(input.servicesRoot);
    const serviceRoot = path.join(root, id);
    const manifestPath = path.join(serviceRoot, "service.json");
    if (path.dirname(serviceRoot) !== root || path.basename(serviceRoot) !== id || !samePath(serviceRoot, input.service.serviceRoot) ||
        !samePath(manifestPath, input.service.manifestPath)) return { revision: null, reasonCode: "source_unavailable" };
    const rootStat = await checkedDirectory(root);
    const serviceStat = await checkedDirectory(serviceRoot);
    if (serviceStat.dev !== rootStat.dev) return { revision: null, reasonCode: "source_unavailable" };
    const manifestStat = await lstat(manifestPath, { bigint: true });
    if (!manifestStat.isFile() || manifestStat.isSymbolicLink()) return { revision: null, reasonCode: "source_unavailable" };
    const custody = await readStrictProcessOwnershipCustody(input.workspaceRoot);
    if (!custody.registry) return { revision: null, reasonCode: "source_unavailable" };
    let runtimeOwnership = null;
    if (input.allocationId) {
      runtimeOwnership = custody.registry.entries.find(row => row.ownerType === "runtime" &&
        row.generationId === input.generation && row.allocation.revision === input.allocationId &&
        row.pid === process.pid && row.lifecycleState === "running" && row.identityStatus === "owned" &&
        samePath(row.ownerRoot, root));
      const allocation = await readRuntimeEndpointAllocationPlan(input.workspaceRoot);
      const host = await readRuntimeInstanceRegistry();
      if (!runtimeOwnership || allocation?.allocationId !== input.allocationId ||
          allocation.generationId !== input.generation || allocation.phase !== "reserved" ||
          !samePath(allocation.servicesRoot, root) ||
          !host.instances.some(row => row.generationId === input.generation && row.status === "active") ||
          host.instances.some(row => row.generationId !== input.generation && row.status !== "stale" &&
            samePath(row.servicesRoot, root))) return { revision: null, reasonCode: "source_unavailable" };
    }
    const rows = custody.registry.entries.filter(row => row.ownerType === "service" &&
      (row.serviceId === id || row.ownerId === id || samePath(row.ownerRoot, serviceRoot)));
    if (rows.some(row => row.lifecycleState !== "stopped" || row.pid !== null || row.identity !== null ||
        row.identityStatus !== "not_running")) return { revision: null, reasonCode: "source_unavailable" };
    const revision = createHash("sha256").update(JSON.stringify({
      root, workspace: custody.registry.workspaceId, generation: input.generation, allocationId: input.allocationId,
      rootIdentity: [rootStat.dev, rootStat.ino].map(String),
      serviceIdentity: [serviceStat.dev, serviceStat.ino, serviceStat.ctimeNs].map(String),
      manifestIdentity: [manifestStat.dev, manifestStat.ino, manifestStat.ctimeNs].map(String),
      manifest: createHash("sha256").update(await readFile(manifestPath)).digest("hex"),
      definition: input.definitionRevision, runtimeOwnership, ownership: rows,
      installed: lifecycle.installArtifacts,
    })).digest("hex");
    return { revision: `service-removal-${revision}`, reasonCode: null };
  } catch {
    return { revision: null, reasonCode: "source_unavailable" };
  }
}

export async function detachServiceForRemoval(input: {
  workspaceRoot: string;
  servicesRoot: string;
  serviceId: string;
  expectedRevision: string;
  inspect: () => Promise<RemovalInspection>;
}): Promise<void> {
  if (process.platform === "win32") throw new ApiError("unsupported_capability", 422, "Private service custody is unavailable on this platform.");
  await withWorkspaceLifecycleLock(input.workspaceRoot, async () => {
    const root = path.resolve(input.servicesRoot);
    const source = path.join(root, input.serviceId);
    if (path.dirname(source) !== root || path.basename(source) !== input.serviceId) {
      throw new ApiError("binding_stale", 409, "The service removal target changed.");
    }
    const current = await input.inspect();
    if (current.revision !== input.expectedRevision) throw new ApiError("binding_stale", 409, "The service removal plan changed.");

    const custodyRoot = path.join(root, REMOVED_SERVICE_CUSTODY_DIRECTORY);
    await mkdir(custodyRoot, { mode: 0o700 }).catch(error => {
      if ((error as NodeJS.ErrnoException).code !== "EEXIST") throw error;
    });
    const custodyStat = await checkedDirectory(custodyRoot);
    if (process.getuid && (custodyStat.uid !== BigInt(process.getuid()) || (custodyStat.mode & 0o077n) !== 0n)) {
      throw new ApiError("source_unavailable", 503, "Private removal custody is unavailable.");
    }
    const privateSlot = await mkdtemp(path.join(custodyRoot, "service-"));
    let detached = false;
    try {
      await syncDurableDirectory(custodyRoot);
      await syncDurableDirectory(root);
      // Recheck immediately before the single namespace change, after creating
      // and flushing the private destination.
      if ((await input.inspect()).revision !== input.expectedRevision) {
        throw new ApiError("binding_stale", 409, "The service removal plan changed.");
      }
      await rename(source, path.join(privateSlot, "service"));
      detached = true;
      forgetServiceLifecycleState(input.serviceId);
      await syncDurableDirectory(privateSlot);
      await syncDurableDirectory(root);
    } finally {
      if (!detached) await rmdir(privateSlot).catch(() => undefined);
    }
  });
}
