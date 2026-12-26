// Only the #2300 controller's generated, stopped workspace is eligible.
// Do not translate, erase or replace live state to satisfy an older reader.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { cp, lstat, readdir, readFile, rename } from "node:fs/promises";
import { dirname, isAbsolute, join } from "node:path";
import { spawnSync } from "node:child_process";
import { fixture } from "./http-fixtures.mjs";
import { runSetupAcceptance } from "./setup.mjs";
const [bin, prior] = process.argv.slice(2);
assert.ok(
  bin && prior && isAbsolute(bin) && isAbsolute(prior) && bin !== prior,
);
const gateway = join(prior, "lasso-gateway");
const digest = async (p) =>
  createHash("sha256")
    .update(await readFile(p))
    .digest("hex");
const previous = await digest(gateway);
assert.notEqual(previous, await digest(join(bin, "lasso-gateway")));
async function tree(path) {
  const s = await lstat(path);
  assert.ok(!s.isSymbolicLink());
  if (s.isFile()) return digest(path);
  assert.ok(s.isDirectory());
  const out = [];
  for (const name of (await readdir(path)).sort())
    out.push([name, await tree(join(path, name))]);
  return out;
}
let origin,
  backup,
  original,
  checkpoint = "before-rehearsal";
const rollbackTrial = {
  async save(root) {
    origin = join(root, ".service-lasso/native-state");
    backup = join(dirname(root), "protected-before-effects");
    original = await tree(origin);
    await cp(origin, backup, {
      recursive: true,
      errorOnExist: true,
      force: false,
    });
    assert.deepEqual(await tree(backup), original);
  },
  async exercise({ root, catalog, admin, observer, brokerIdentity, read }) {
    const args = [
      root,
      catalog,
      join(prior, "lasso-process-custodian"),
      join(prior, "lasso-api"),
    ];
    const env = {
      PATH: "",
      SERVICE_LASSO_API_TOKEN: admin,
      LASSO_OBSERVER_TOKEN: observer,
      LASSO_BROKER_WORKSPACE: "1",
      ...brokerIdentity,
    };
    checkpoint = "prior-refusal";
    const settled = await tree(origin);
    const document = JSON.parse(
      await readFile(join(origin, "state.json"), "utf8"),
    ).documents;
    assert.equal(document["lifecycle-v1"].phase, "stopped");
    assert.equal(document["service-metrics-v1"].services.demo.launchCount, 1);
    const reject = spawnSync(gateway, args, {
      env,
      timeout: 20000,
      maxBuffer: 8192,
    });
    assert.ok(
      !reject.error &&
        reject.status === 1 &&
        reject.signal === null &&
        reject.stdout.length === 0,
    );
    assert.deepEqual(await tree(origin), settled);
    checkpoint = "recover-original";
    const saved = join(dirname(root), "held-newer-native-state");
    await rename(origin, saved);
    assert.deepEqual(await tree(backup), original);
    await cp(backup, origin, {
      recursive: true,
      errorOnExist: true,
      force: false,
    });
    assert.deepEqual(await tree(origin), original);
    const owner = fixture(gateway, args, env);
    try {
      const api = await owner.ready;
      for (const action of ["start", "stop"]) {
        const r = await read(
          api,
          "/api/services/demo/" + action,
          admin,
          "POST",
          { confirm: true },
        );
        assert.equal(r.status, 200);
        assert.equal(r.body.state.running, action === "start");
      }
    } finally {
      assert.equal(await owner.close(), true);
    }
    checkpoint = "retained-snapshots";
    assert.deepEqual(await tree(backup), original);
    assert.deepEqual(await tree(saved), settled);
    await rename(origin, join(dirname(root), "previous-reader-effects"));
    await rename(saved, origin);
    assert.deepEqual(await tree(origin), settled);
    assert.equal(await digest(gateway), previous);
    checkpoint = "complete";
  },
};
const result = await runSetupAcceptance(bin, { rollbackTrial });
assert.ok(
  result.ok && checkpoint === "complete",
  checkpoint + " " + result.failures?.[0],
);
console.log(
  JSON.stringify({
    ok: true,
    qualified: false,
    previous,
    oldReaderRefused: true,
    previousRestored: true,
    newerRetained: true,
  }),
);
