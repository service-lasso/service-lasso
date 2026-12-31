// Generated, stopped reference producers only. Keep both exclusions until verification.
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { createInterface } from "node:readline";
import {
  chmod,
  mkdir,
  rmdir,
  link,
  readFile,
  readdir,
  lstat,
  rename,
  symlink,
  unlink,
  writeFile,
} from "node:fs/promises";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

export async function verifySnapshot({
  root,
  companion,
  native,
  generated,
  members,
  build,
  digest,
}) {
  const stage = join(root, "return-staged");
  const copy = join(root, "return-protected");
  const verify = () =>
    assert.deepEqual(native("verify-return"), {
      snapshot: "verified",
      members: Object.keys(members).length,
      adoption: false,
    });
  native("resume-snapshot", 1);
  async function interrupt(mode, expected) {
    const child = spawn(companion, [root, mode], {
      env: { PATH: "" },
      stdio: ["ignore", "pipe", "ignore"],
    });
    const exit = once(child, "exit");
    const lines = createInterface({ input: child.stdout });
    try {
      const [message] = await once(lines, "line", {
        signal: AbortSignal.timeout(10000),
      });
      assert.equal(message, expected);
      assert.match(native("resume-snapshot", 1).stderr, /native lease held/);
    } finally {
      if (child.exitCode === null && child.signalCode === null)
        child.kill("SIGKILL");
      const [, signal] = await exit;
      lines.close();
      assert.equal(signal, "SIGKILL");
    }
  }
  const contents = async () => (await readdir(stage, {recursive:true})).sort();
  await interrupt("pause-prefix", "PREFIX");
  const before = await contents();
  const files = before.filter(name => Object.hasOwn(members, name));
  assert.deepEqual(files, Object.keys(members).sort().slice(0, 2));
  const preserved = await Promise.all(files.map(name => lstat(join(stage,name))));
  const member = join(stage,files[0]);
  const bytes = await readFile(member);
  assert.ok(bytes.length);
  const reject = async () => {
    native("resume-prefix", 1);
    await assert.rejects(lstat(copy), {code:"ENOENT"});
  };
  native("resume-snapshot", 1);
  await writeFile(member,bytes.subarray(0,bytes.length-1));
  await reject();
  assert.equal((await lstat(member)).size,bytes.length-1);
  await writeFile(member,bytes);
  await chmod(member,0o644);
  await reject();
  await chmod(member,0o600);
  const held = join(root,"held-prefix");
  await rename(member,held);
  await reject();
  await symlink(held,member);
  await reject();
  await unlink(member);
  await rename(held,member);
  await link(member,held);
  await reject();
  await unlink(held);
  const inventory = join(stage,"INVENTORY.json");
  const exact = await readFile(inventory);
  await writeFile(inventory,"{}");
  await reject();
  assert.equal(await readFile(inventory,"utf8"),"{}");
  await writeFile(inventory,exact);
  const extra = join(stage,"unknown");
  await writeFile(extra,"foreign",{flag:"wx",mode:0o600});
  await reject();
  assert.equal(await readFile(extra,"utf8"),"foreign");
  await unlink(extra);
  assert.deepEqual(await contents(),before);
  await interrupt("pause-resumed","STAGED");
  native("resume-prefix",1);
  for(const [i,name] of files.entries()){
    assert.equal((await lstat(join(stage,name))).ino,preserved[i].ino);
    assert.equal(digest(await readFile(join(stage,name))),members[name]);
  }
  native("verify-return", 1);
  native("snapshot", 1);
  const effect = join(stage, "services/protected-demo/data/effects");
  const later = join(stage, "unexpected");
  await writeFile(effect, "modified");
  native("resume-snapshot", 1);
  assert.equal(await readFile(effect, "utf8"), "modified");
  await writeFile(effect, "x");
  await chmod(effect, 0o644);
  native("resume-snapshot", 1);
  await chmod(effect, 0o600);
  await rename(effect, later);
  native("resume-snapshot", 1);
  await symlink(later, effect);
  native("resume-snapshot", 1);
  await unlink(effect);
  await rename(later, effect);
  await link(effect, later);
  native("resume-snapshot", 1);
  await unlink(later);
  await writeFile(later, "extra", { flag: "wx", mode: 0o600 });
  native("resume-snapshot", 1);
  await unlink(later);
  await writeFile(copy, "occupied", { flag: "wx", mode: 0o600 });
  native("resume-snapshot", 1);
  assert.equal(await readFile(copy, "utf8"), "occupied");
  await unlink(copy);
  const originalEffect = join(root, "services/protected-demo/data/effects");
  assert.equal(await readFile(originalEffect, "utf8"), "x");
  assert.deepEqual(native("resume-snapshot"), {
    snapshot: "verified",
    members: Object.keys(members).length,
    adoption: false,
  });
  native("snapshot", 1);
  native("resume-snapshot", 1);
  verify();
  const workspace = join(copy, "workspace"),
    base = join(workspace, ".service-lasso");
  const load = (file) => import(pathToFileURL(join(build, file)).href);
  const { readLocalOperatorAuthState, materialFromState } = await load(
    "runtime/auth/local-auth-store.js",
  );
  const state = await readLocalOperatorAuthState(workspace);
  assert.ok(state);
  const auth = materialFromState(state);
  const [revoked, current, password] = generated.secrets;
  assert.ok(
    auth.verifyLocalSecret(current) &&
      auth.verifyPassword(password) &&
      !auth.verifyLocalSecret(revoked),
  );
  const { readPrivateJson } = await load("runtime/security/private-json.js");
  const ledger = await readPrivateJson(base, join(base, "mcp/operations.json"));
  assert.deepEqual(ledger.operations.map((v) => v.status).sort(), [
    "running",
    "succeeded",
  ]);
  for (const [member, pin] of Object.entries(members)) {
    assert.equal(digest(await readFile(join(root, member))), pin);
    assert.equal(digest(await readFile(join(copy, member))), pin);
  }
  const returned = join(copy, "services/protected-demo/data/effects");
  await writeFile(returned, "changed");
  native("verify-return", 1);
  native("restore-operator", 1);
  await writeFile(returned, "x");
  verify();
  // Interrupt after durable staging, before the exclusive publish.
  {
    native("resume-operator", 1);
    await interrupt("pause-operator", "OPERATOR");
    const pending = join(root, "writer-staged");
    const target = join(root, "writer-trial");
    const absent = async file => assert.rejects(lstat(file), { code: "ENOENT" });
    await absent(target);
    const selected = Object.keys(members).filter(
      key => !key.startsWith("workspace/.service-lasso/secretsbroker/"),
    );
    const effect = "services/protected-demo/data/effects";
    const staged = join(pending, effect);
    const identity = await lstat(staged);
    await writeFile(staged, "changed");
    native("resume-operator", 1);
    await writeFile(staged, "x");
    const extra = join(pending, "foreign");
    await symlink(staged, extra);
    native("resume-operator", 1);
    await unlink(extra);
    await rename(staged, extra);
    native("resume-operator", 1);
    await rename(extra, staged);
    await absent(target);
    await mkdir(target, { mode: 0o700 });
    native("resume-operator", 1);
    assert.deepEqual(await readdir(target), []);
    await rmdir(target);
    assert.deepEqual(native("resume-operator"), {
      operator: "restored", members: selected.length, adoption: false,
    });
    await absent(pending);
    await absent(join(target, "workspace/.service-lasso/secretsbroker"));
    const restored = await lstat(join(target, effect));
    assert.equal(restored.ino, identity.ino);
    assert.equal(restored.dev, identity.dev);
    for (const key of selected) {
      assert.equal(digest(await readFile(join(target, key))), members[key]);
    }
    native("restore-operator", 1);
    native("resume-operator", 1);
    verify();
  }
  return copy;
}
