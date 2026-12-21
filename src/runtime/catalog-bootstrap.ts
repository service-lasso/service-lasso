import { copyFile, lstat, mkdir, readFile } from "node:fs/promises";
import { constants } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

// Only the ordinary installed npm scaffold opts into this behavior. Source and
// SDK runtimes retain their existing services-root requirements.
export async function bootstrapInstalledCatalog(servicesRoot: string): Promise<boolean> {
  const packageRoot = fileURLToPath(new URL("../../", import.meta.url));
  let manifest;
  let pkg;
  try {
    manifest = JSON.parse(await readFile(path.join(packageRoot, "publish-artifact.json"), "utf8"));
    pkg = JSON.parse(await readFile(path.join(packageRoot, "package.json"), "utf8"));
  } catch { return false; }
  if (pkg.name !== "@service-lasso/service-lasso" || manifest.packageName !== pkg.name ||
      manifest.version !== pkg.version || manifest.operatorCatalog !== "services" ||
      manifest.artifactKind !== "bounded-npm-publish-payload") return false;

  async function directory(target: string): Promise<void> {
    try { await mkdir(target); } catch (error) {
      if ((error as NodeJS.ErrnoException).code !== "EEXIST") throw error;
    }
    const info = await lstat(target);
    if (!info.isDirectory() || info.isSymbolicLink()) throw new Error("Operator catalog destination must be a real directory.");
  }
  await directory(servicesRoot);
  for (const id of ["@cli", "@tui"]) {
    const target = path.join(servicesRoot, id);
    await directory(target);
    try {
      await copyFile(path.join(packageRoot, "services", id, "service.json"), path.join(target, "service.json"), constants.COPYFILE_EXCL);
    } catch (error) {
      if ((error as NodeJS.ErrnoException).code !== "EEXIST") throw error;
      // Existing definitions, links and all state belong to the consumer.
    }
  }
  return true;
}
