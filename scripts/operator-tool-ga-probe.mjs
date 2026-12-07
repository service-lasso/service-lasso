import { mkdir, writeFile } from "node:fs/promises";
import path from "node:path";

export const GA_PROBE_SERVICE_ID = "bundle-proof";
export const GA_PROBE_SERVICE_NAME = "Bundle proof";

// This is a real discovery input in an owned catalog, never a fabricated API
// response. No install/start is requested and the process cannot autostart.
export async function createGaProbeCatalog(root) {
  const servicesRoot = path.join(root, "services");
  const directory = path.join(servicesRoot, GA_PROBE_SERVICE_ID);
  await mkdir(directory, { recursive: true });
  await writeFile(path.join(directory, "service.json"), JSON.stringify({
    id: GA_PROBE_SERVICE_ID, name: GA_PROBE_SERVICE_NAME, version: "0.0.0",
    description: "Owned read-only bundled operator client acceptance input.",
    enabled: true, autostart: false, executable: process.execPath,
    args: ["-e", "process.exit(0)"],
  }));
  return servicesRoot;
}

export async function verifyGaProbeCatalog(apiUrl, token) {
  const response = await fetch(`${apiUrl}/api/operator/v2/services`, {
    headers: { "x-service-lasso-admin-token": token }, signal: AbortSignal.timeout(5_000),
  });
  const envelope = await response.json();
  const row = envelope.data?.rows?.find(row => row.serviceId === GA_PROBE_SERVICE_ID);
  if (response.status !== 200 || envelope.contractVersion !== "service-lasso-operator.v2" ||
      !row || row.displayName !== GA_PROBE_SERVICE_NAME || row.running !== "no") {
    throw new Error("extracted Core did not project the owned stable GA probe service");
  }
  return { serviceId: row.serviceId, displayName: row.displayName, running: row.running, contractVersion: envelope.contractVersion };
}

export function isolateGaProbeRegistries(root) {
  const keys = { SERVICE_LASSO_INSTANCE_REGISTRY_PATH: path.join(root, "instances.json"), SERVICE_LASSO_HOST_PORT_REGISTRY_PATH: path.join(root, "ports.json") };
  const prior = new Map(Object.keys(keys).map(key => [key, process.env[key]]));
  Object.assign(process.env, keys);
  return () => { for (const [key, value] of prior) { if (value === undefined) delete process.env[key]; else process.env[key] = value; } };
}
