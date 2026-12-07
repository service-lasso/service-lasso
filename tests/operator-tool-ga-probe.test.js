import test from "node:test";
import assert from "node:assert/strict";
import { mkdtemp, rm } from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { randomBytes } from "node:crypto";
import { createGaProbeCatalog, verifyGaProbeCatalog, isolateGaProbeRegistries } from "../scripts/operator-tool-ga-probe.mjs";

test("GA-2089 terminal fixture preflight requires the actual owned v2 row and stopped state", async () => {
  const root = await mkdtemp(path.join(os.tmpdir(), "ga-tools-api-probe-"));
  const previousToken = process.env.SERVICE_LASSO_LOCAL_ADMIN_TOKEN;
  const previousRegistry = process.env.SERVICE_LASSO_INSTANCE_REGISTRY_PATH;
  const restore = isolateGaProbeRegistries(root);
  process.env.SERVICE_LASSO_LOCAL_ADMIN_TOKEN = randomBytes(32).toString("hex");
  let server;
  try {
    const { startApiServer } = await import("../dist/server/index.js");
    const servicesRoot = await createGaProbeCatalog(root);
    server = await startApiServer({ port: 0, servicesRoot, workspaceRoot: path.join(root, "workspace"), autostart: false, monitor: false, updateScheduler: false });
    assert.deepEqual(await verifyGaProbeCatalog(server.url, process.env.SERVICE_LASSO_LOCAL_ADMIN_TOKEN), {
      serviceId: "bundle-proof", displayName: "Bundle proof", running: "no", contractVersion: "service-lasso-operator.v2",
    });
    await rm(path.join(servicesRoot, "bundle-proof"), { recursive: true });
    await assert.rejects(verifyGaProbeCatalog(server.url, process.env.SERVICE_LASSO_LOCAL_ADMIN_TOKEN), /did not project/);
    assert.equal(process.env.SERVICE_LASSO_INSTANCE_REGISTRY_PATH, path.join(root, "instances.json"));
  } finally {
    await server?.stop(); restore();
    if (previousToken === undefined) delete process.env.SERVICE_LASSO_LOCAL_ADMIN_TOKEN;
    else process.env.SERVICE_LASSO_LOCAL_ADMIN_TOKEN = previousToken;
    assert.equal(process.env.SERVICE_LASSO_INSTANCE_REGISTRY_PATH, previousRegistry);
    await rm(root, { recursive: true, force: true });
  }
});
