// Generated, stopped reference producers only. Keep both exclusions until verification.
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { createInterface } from "node:readline";
import {
  chmod,
  link,
  readFile,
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
  const child = spawn(companion, [root, "pause-snapshot"], {
    env: { PATH: "" },
    stdio: ["ignore", "pipe", "ignore"],
  });
  const exit = once(child, "exit");
  const lines = createInterface({ input: child.stdout });
  try {
    const [message] = await once(lines, "line", {
      signal: AbortSignal.timeout(10000),
    });
    assert.equal(message, "STAGED");
    assert.match(native("resume-snapshot", 1).stderr, /native lease held/);
  } finally {
    if (child.exitCode === null && child.signalCode === null)
      child.kill("SIGKILL");
    const [, signal] = await exit;
    lines.close();
    assert.equal(signal, "SIGKILL");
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
  await writeFile(returned, "x");
  verify();
  return copy;
}
