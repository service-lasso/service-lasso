import test from "node:test";
import assert from "node:assert/strict";
import {
  mkdir,
  mkdtemp,
  readdir,
  readFile,
  rm,
  symlink,
  writeFile,
} from "node:fs/promises";
import { join } from "node:path";
import { tmpdir } from "node:os";
import {
  ensureRuntimeConfig,
  resolveRuntimeConfig,
} from "../dist/runtime/config.js";
import { ensureWorkspaceAuthority } from "../dist/runtime/workspace/authority.js";
import { runWorkspaceLifecycleCommand } from "../dist/runtime/lifecycle/workspace-commands.js";

test("legacy writers refuse native markers before authority, permission audit or lock creation", async (t) => {
  const root = await mkdtemp(join(tmpdir(), "legacy-exclusion-"));
  t.after(() => rm(root, { recursive: true, force: true }));
  const servicesRoot = join(root, "services");
  await mkdir(servicesRoot);
  async function refuse(
    workspaceRoot,
    error = /Native workspace requires the Rust runtime/,
  ) {
    const config = resolveRuntimeConfig({ workspaceRoot, servicesRoot });
    await assert.rejects(ensureWorkspaceAuthority(config), error);
    await assert.rejects(ensureRuntimeConfig(config), error);
    for (const action of ["start", "stop", "restart"]) {
      await assert.rejects(
        runWorkspaceLifecycleCommand({
          ...config,
          action,
          includeBaseline: false,
        }),
        error,
      );
    }
  }
  for (const name of [
    "native-state",
    "native-instance.json",
    "native-instance.pending.json",
  ]) {
    const lane = join(root, name);
    const folder = join(lane, ".service-lasso");
    await mkdir(folder, { recursive: true });
    await writeFile(join(folder, name), "{malformed");
    await refuse(lane);
    assert.deepEqual(await readdir(folder), [name]);
    assert.equal(await readFile(join(folder, name), "utf8"), "{malformed");
  }
  const real = join(root, "native");
  const folder = join(real, ".service-lasso");
  await mkdir(join(folder, "native-state"), { recursive: true });
  const link = join(root, "alias");
  await symlink(real, link, "junction");
  await refuse(link);
  assert.deepEqual(await readdir(folder), ["native-state"]);
  const redirected = join(root, "redirected");
  await mkdir(redirected);
  await symlink(servicesRoot, join(redirected, ".service-lasso"), "junction");
  await refuse(redirected, /Unsafe workspace state directory/);
  assert.deepEqual(await readdir(servicesRoot), []);
  if (process.platform !== "win32") {
    const dangling = join(root, "dangling");
    await mkdir(join(dangling, ".service-lasso"), { recursive: true });
    await symlink(
      join(root, "absent"),
      join(dangling, ".service-lasso", "native-state"),
    );
    await refuse(dangling);
    assert.deepEqual(await readdir(join(dangling, ".service-lasso")), [
      "native-state",
    ]);
  }
  const ordinary = { workspaceRoot: join(root, "ordinary"), servicesRoot };
  const owners = await Promise.all([
    ensureWorkspaceAuthority(ordinary),
    ensureWorkspaceAuthority(ordinary),
  ]);
  assert.match(owners[0], /^wsa_[a-f0-9]{32}$/);
  assert.equal(owners[0], owners[1]);
});
