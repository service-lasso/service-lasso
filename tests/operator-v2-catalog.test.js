import test from "node:test";
import assert from "node:assert/strict";
import { readFile, mkdir, readdir } from "node:fs/promises";
import path from "node:path";
import { catalogFixture } from "./helpers/operator-v2-catalog-fixture.mjs";
import {
  listOperatorV2Catalog,
  prepareOperatorV2CatalogInstall,
  restoreOperatorV2CatalogInstall,
} from "../dist/server/operator-v2-catalog.js";

test("AC-P192-2 pins actual archive bytes, atomically registers, and reconciles distinct package/service IDs", async () => {
  const fixture = await catalogFixture();
  try {
    const prepared = await prepareOperatorV2CatalogInstall(fixture.context, {
      packageId: "different-package",
    });
    assert.match(prepared.selection.sha256, /^[a-f0-9]{64}$/);
    const before = await listOperatorV2Catalog(fixture.context);
    assert.equal(before[0].installed, false);
    assert.doesNotMatch(JSON.stringify(before), /PRIVATE_CANARY/);
    const restored = await restoreOperatorV2CatalogInstall(fixture.context, prepared.previewId);
    const plan = await restored.facade.preflight("service_install", restored.parameters);
    assert.equal((await restored.facade.execute("service_install", restored.parameters, plan)).ok, true);
    assert.equal(
      JSON.parse(
        await readFile(path.join(fixture.context.servicesRoot, "catalog-service/service.json"), "utf8"),
      ).version,
      "v1",
    );
    const after = await listOperatorV2Catalog(fixture.context);
    assert.equal(after[0].installed, true);
    assert.equal(after[0].serviceId, "catalog-service");
    assert.equal((await restored.facade.preflight("service_install", restored.parameters)).executable, false);
    assert.deepEqual(
      (await readdir(fixture.context.servicesRoot)).filter((name) => name.startsWith(".catalog-install-")),
      [],
    );
    await assert.rejects(
      restoreOperatorV2CatalogInstall({ ...fixture.context, generation: "changed" }, prepared.previewId),
      /unavailable/,
    );
    await assert.rejects(
      restored.facade.preflight("service_install", { serviceId: "catalog-service" }),
      /stale/,
    );
  } finally {
    await fixture.close();
  }
});
test("AC-P192-2 changed bytes and occupied destination fail closed without overwriting", async () => {
  const fixture = await catalogFixture();
  try {
    const prepared = await prepareOperatorV2CatalogInstall(fixture.context, {
      packageId: "different-package",
    });
    const plan = await prepared.facade.preflight("service_install", prepared.parameters);
    fixture.mutate();
    assert.equal((await prepared.facade.execute("service_install", prepared.parameters, plan)).ok, false);
    assert.deepEqual(await readdir(fixture.context.servicesRoot), []);
    await mkdir(path.join(fixture.context.servicesRoot, "catalog-service"));
    await assert.rejects(prepared.facade.execute("service_install", prepared.parameters, plan), /changed/);
  } finally {
    await fixture.close();
  }
});
