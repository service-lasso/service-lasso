import test from "node:test";
import assert from "node:assert/strict";
import { access, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { spawn } from "node:child_process";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

async function waitFor(file, timeoutMs = 5_000) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    try { await access(file); return JSON.parse(await readFile(file, "utf8")); } catch { await new Promise((resolve) => setTimeout(resolve, 10)); }
  }
  throw new Error(`Timed out waiting for ${path.basename(file)}`);
}

function observe(config) {
  const child = spawn(process.execPath, [fileURLToPath(new URL("../scripts/admin-receipt-provider-observer.mjs", import.meta.url)), config], { stdio: "ignore", windowsHide: true });
  let error;
  child.on("error", (value) => { error = value; });
  // Register immediately: even the fast fixture may finish before receipt reads.
  const closed = new Promise((resolve) => child.once("close", (code, signal) => resolve({ code, signal, error })));
  return { child, closed, paused: false };
}

async function bounded(promise) {
  let timer;
  try {
    return await Promise.race([promise, new Promise((_, reject) => { timer = setTimeout(() => reject(new Error("fixture observer close unconfirmed")), 5_000); })]);
  } finally { clearTimeout(timer); }
}

async function dispose(root, observer, passed, release) {
  let confirmed = !observer;
  if (observer) {
    try {
      if (observer.paused) observer.child.kill("SIGCONT");
      if (release) await writeFile(release, "release\n", { flag: "wx" }).catch((error) => { if (error.code !== "EEXIST") throw error; });
      const result = await bounded(observer.closed);
      const receipt = await waitFor(path.join(root, "private-observer", "close.json"));
      confirmed = !result.error && result.code === 0 && result.signal === null
        && receipt.providerTerminal?.childCloseObserved === true
        && receipt.providerTerminal.stdoutClosed === true && receipt.providerTerminal.stderrClosed === true;
    } catch { observer.child.unref(); }
  }
  if (passed && confirmed) await rm(root, { recursive: true, force: true, maxRetries: 4, retryDelay: 100 });
  else console.error(`Retained owned provider-observer fixture at ${root}`);
  assert.ok(confirmed, "fixture observer/provider shutdown was not confirmed");
}

async function durableFixture(lateObserver = false) {
  const root = await mkdtemp(path.join(os.tmpdir(), "service-lasso-provider-observer-"));
  const observerRoot = path.join(root, "private-observer");
  const provider = path.join(root, "provider.mjs");
  const config = path.join(root, "config.json");
  const release = path.join(root, "release-provider");
  let observer, passed = false;
  try {
    // Exit7 is caused only by the test's release after real unresolved custody.
    // The safety deadline is deliberately a different, failing terminal result.
    await writeFile(provider, `import { access } from 'node:fs/promises';
setInterval(() => process.stdout.write('private-raw\\n'), 20);
setTimeout(() => process.exit(98), 10_000);
while (true) {
  try { await access(process.argv[2]); break; }
  catch { await new Promise(resolve => setTimeout(resolve, 10)); }
}
process.exit(7);
`);
    await writeFile(config, JSON.stringify({ root: observerRoot, command: process.execPath, args: [provider, release], cwd: root, timeoutMs: 40, nonce: "a".repeat(64), source: { head: "b".repeat(40), tree: "c".repeat(40) }, inputs: { workspaceRoot: path.join(root, "workspace"), instanceRegistryPath: path.join(root, "instance-registry.json"), hostPortRegistryPath: path.join(root, "host-port-registry.json") } }));
    observer = observe(config);
    const initial = await waitFor(path.join(observerRoot, "initial.json"));
    const plan = await waitFor(path.join(observerRoot, "plan.json"));
    const activation = await waitFor(path.join(observerRoot, "activation.json"));
    assert.equal(plan.state, "PLAN");
    assert.equal(activation.state, "ACTIVATED");
    assert.equal(initial.plan, "plan.json");
    assert.equal(initial.state, "INITIAL");
    assert.equal(activation.initial, "initial.json");
    if (lateObserver) {
      observer.paused = observer.child.kill("SIGSTOP");
      assert.equal(observer.paused, true);
      try { await new Promise((resolve) => setTimeout(resolve, 350)); }
      finally { assert.equal(observer.child.kill("SIGCONT"), true); observer.paused = false; }
    }
    const unresolved = await waitFor(path.join(observerRoot, "unresolved.json"));
    assert.equal(unresolved.state, "UNRESOLVED");
    assert.equal(unresolved.nonce, initial.nonce);
    assert.equal(unresolved.provider.pid, initial.provider.pid);
    assert.equal(typeof initial.provider.birth, "string");
    assert.ok(initial.provider.birth.length > 0);
    await assert.rejects(access(path.join(observerRoot, "close.json")));
    await writeFile(release, "release\n", { flag: "wx" });
    const closed = await waitFor(path.join(observerRoot, "close.json"));
    assert.equal(closed.unresolved, "unresolved.json");
    assert.deepEqual(closed.provider, initial.provider);
    assert.equal(closed.terminal.exitCode, 7);
    assert.deepEqual(closed.providerTerminal, { childCloseObserved: true, stdoutClosed: true, stderrClosed: true });
    await assert.rejects(writeFile(path.join(observerRoot, "unresolved.json"), "overwrite", { flag: "wx" }));
    passed = true;
  } finally { await dispose(root, observer, passed, release); }
}

test("AC-4BY.2 durable observer writes immutable unresolved custody then an eventual exact close", () => durableFixture());
test("AC-4BY.2 delayed observer retains the same unresolved and exact close custody", { skip: process.platform === "win32" }, () => durableFixture(true));

test("AC-4BY.2 fast provider exit preserves a closed terminal without inventing a birth witness", async () => {
  const root = await mkdtemp(path.join(os.tmpdir(), "service-lasso-provider-fast-exit-"));
  const observerRoot = path.join(root, "private-observer");
  const config = path.join(root, "config.json");
  let observer, passed = false;
  try {
    const provider = path.join(root, "provider.mjs");
    await writeFile(provider, "process.exit(7);\n");
    await writeFile(config, JSON.stringify({ root: observerRoot, command: process.execPath, args: [provider], cwd: root, timeoutMs: 1_000, nonce: "d".repeat(64), source: { head: "e".repeat(40), tree: "f".repeat(40) }, inputs: { workspaceRoot: path.join(root, "workspace"), instanceRegistryPath: path.join(root, "instance-registry.json"), hostPortRegistryPath: path.join(root, "host-port-registry.json") } }));
    observer = observe(config);
    const initial = await waitFor(path.join(observerRoot, "initial.json"));
    const closed = await waitFor(path.join(observerRoot, "close.json"));
    assert.equal(closed.initial, "initial.json");
    assert.equal(closed.plan, "plan.json");
    assert.equal(closed.provider.pid, initial.provider.pid);
    assert.equal(closed.terminal.exitCode, 7);
    if (initial.witness === "UNAVAILABLE") assert.equal(initial.provider.birth, null);
    passed = true;
  } finally { await dispose(root, observer, passed); }
});
