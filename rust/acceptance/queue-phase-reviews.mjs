// Separate generated-only postcommit control; the direct queue trial is unchanged.
import assert from "node:assert/strict";
import { spawn, execFileSync } from "node:child_process";
import { createHash, randomBytes } from "node:crypto";
import { constants } from "node:fs";
import { mkdtemp, mkdir, writeFile, readFile, open, readdir, realpath, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { isAbsolute, join } from "node:path";
import { createInterface } from "node:readline";
import { once } from "node:events";
import { createServer } from "node:net";
import { fileURLToPath } from "node:url";
import { bounded } from "./http-fixtures.mjs";

const sha = b => createHash("sha256").update(b).digest("hex");
const hashJson = v => sha(JSON.stringify(v));
const wrapper = fileURLToPath(new URL("./queue_phase_subreaper.py", import.meta.url));
const nofollow = constants.O_RDONLY | constants.O_NOFOLLOW;

function owner(mode, image, digest, args, env, input) {
  const token = randomBytes(32);
  const proc = spawn("/usr/bin/python3", [wrapper, mode, image, digest, ...args],
    {env, stdio: ["pipe", "pipe", "ignore", "pipe"]});
  proc.on("error", () => {});
  proc.stdin.on("error", () => {});
  const channel = proc.stdio[3];
  channel.on("error", () => {});
  const done = once(proc, "close");
  const lines = createInterface({input: proc.stdout});
  channel.write(token);
  proc.stdin.write(input);
  const ready = (async () => {
    const result = await bounded(Promise.race([once(lines, "line"), done]), 20000, null);
    assert(result && typeof result[0] === "string");
    const url = new URL(JSON.parse(result[0]).api);
    assert(url.protocol === "http:" && url.hostname === "127.0.0.1" && url.port &&
      !url.username && !url.password && url.pathname === "/" && !url.search && !url.hash);
    return url.origin;
  })();
  async function message(tag) {
    let bytes = Buffer.alloc(0);
    while (bytes.length < 33) {
      const part = channel.read(33 - bytes.length);
      if (part) bytes = Buffer.concat([bytes, part]);
      else assert(await bounded(once(channel, "readable"), 20000, null));
    }
    assert(bytes.equals(Buffer.concat([Buffer.from(tag), token])));
    assert.equal(channel.read(), null);
  }
  return {ready, message, async finish(command) {
    channel.write(Buffer.concat([Buffer.from(command), token]));
    await message("D");
    const result = await bounded(done, 20000, null);
    assert.deepEqual(result, [0, null]);
    lines.close();
  }, async abandon() {
    channel.destroy();
    const result = await bounded(done, 30000, null);
    lines.close();
    return result !== null;
  }};
}

async function physical(dir, name, held) {
  const file = await open(`/proc/self/fd/${dir.fd}/${name}`, nofollow);
  held.push(file);
  const stat = await file.stat();
  assert(stat.isFile() && stat.nlink === 1 && stat.size > 0 && stat.size <= 16 * 1024 * 1024);
  const bytes = Buffer.alloc(stat.size);
  let offset = 0;
  while (offset < bytes.length) {
    const read = await file.read(bytes, offset, bytes.length - offset, offset);
    assert(read.bytesRead > 0);
    offset += read.bytesRead;
  }
  const after = await file.stat();
  assert(after.dev === stat.dev && after.ino === stat.ino && after.size === stat.size);
  return {file, stat, bytes};
}

try {
  const [bin, overlay, revision, overlayDigest, normalDigest] = process.argv.slice(2);
  assert.equal(process.argv.length, 7);
  assert(isAbsolute(bin) && isAbsolute(overlay) && /^[0-9a-f]{40}$/.test(revision));
  assert(/^[0-9a-f]{64}$/.test(overlayDigest) && /^[0-9a-f]{64}$/.test(normalDigest));
  assert.equal(execFileSync("git", ["rev-parse", "HEAD"], {encoding:"utf8"}).trim(), revision);
  assert.equal(execFileSync("git", ["status", "--porcelain", "--untracked-files=no"], {encoding:"utf8"}), "");
  const root = await mkdtemp(join(tmpdir(), "lasso-queue-phase-"));
  const work = join(root, "work"), services = join(root, "services");
  const admin = randomBytes(32).toString("hex"), observer = randomBytes(32).toString("hex");
  const env = {PATH:"", HOME:root, SERVICE_LASSO_API_TOKEN:admin, LASSO_OBSERVER_TOKEN:observer};
  const held = [];
  let active, clean = false, api;
  async function call(route, status = 200, body) {
    const response = await fetch(api + route, {method:body ? "POST" : "GET", headers:{
      authorization:"Bearer " + admin, ...(body ? {"content-type":"application/json"} : {})},
      body:body && JSON.stringify(body), signal:AbortSignal.timeout(10000)});
    const text = await response.text();
    assert(![root, admin, observer].some(v => text.includes(v)));
    assert.equal(response.status, status);
    const value = JSON.parse(text);
    return value.data ?? value;
  }
  try {
    const reserved = createServer();
    reserved.listen(0, "127.0.0.1");
    await once(reserved, "listening");
    const port = reserved.address().port;
    reserved.close();
    await once(reserved, "close");
    await mkdir(work, {mode:0o700});
    await mkdir(join(services, "slow"), {recursive:true});
    await writeFile(join(services, "slow", "service.json"), JSON.stringify({
      id:"slow", name:"Slow", executable:join(bin, "lasso-process-fixture"),
      args:["leaf", "127.0.0.1:${SERVICE_PORT}"], ports:{service:port},
      healthchecks:[{type:"tcp", port:"${SERVICE_PORT}", start_period:2500}],
    }));
    const previous = randomBytes(32);
    const args = [work, services, join(bin, "lasso-process-custodian"), join(bin, "lasso-api")];
    active = owner("crash", overlay, overlayDigest, args, {...env, LASSO_SUPERVISED_HTTP:"start-v1"}, previous);
    api = await active.ready;
    const queue = "/api/operator/v2/queue", execute = "/api/operator/v2/services/slow/execute";
    const queued = await call("/api/operator/actions/record", 200, {
      dedupeKey:"slow", source:{kind:"blocked_start", serviceId:"slow", reference:"check"},
      title:"Queue", severity:"warning", summary:"Needs review", evidence:[{label:"proof", value:"fixture"}],
    });
    const selected = await call(queue + "?serviceId=slow");
    const plan = await call(queue + "/" + queued.queue.items[0].id + "/preview", 200,
      {expectedRevision:selected.sourceRevision});
    const request = {planId:plan.planId, confirmationId:plan.confirmation.id,
      confirmationResponse:plan.confirmation.phraseKey, expectedRevision:plan.expectedRevision,
      idempotencyKey:randomBytes(16).toString("hex")};
    const pending = call(execute, 200, request).then(() => "unexpected", () => "lost");
    await active.message("P");

    // Hold each directory and file without following links until the actor is killed.
    let dir = await open(root, nofollow | constants.O_DIRECTORY); held.push(dir);
    for (const part of ["work", ".service-lasso", "native-state"]) {
      dir = await open(`/proc/self/fd/${dir.fd}/${part}`, nofollow | constants.O_DIRECTORY);
      held.push(dir);
    }
    const head = await physical(dir, "state.json", held);
    const receipt = await physical(dir, "accepted.json", held);
    assert(head.stat.dev !== receipt.stat.dev || head.stat.ino !== receipt.stat.ino);
    assert(head.bytes.equals(receipt.bytes));
    const files = await readdir(`/proc/self/fd/${dir.fd}`);
    for (const name of ["journal.json", "candidate.json", "accepted.tmp"]) assert(!files.includes(name));
    const snapshot = JSON.parse(head.bytes), docs = snapshot.documents;
    assert(Number.isSafeInteger(snapshot.generation) && snapshot.generation > 0);
    assert.equal(docs["lifecycle-v1"].phase, "ownership_persisted");
    assert.equal(docs["lifecycle-v1"].pending, "slow");
    const records = Object.entries(docs["operator-operations-v1"]);
    const matches = records.filter(([, r]) => r.operation.status === "running" &&
      r.operation.serviceId === "slow" && r.operation.actionId === "queue_plan_execute");
    assert.equal(matches.length, 1);
    const [key, operation] = matches[0];
    const adminHash = createHash("sha256").update(admin).digest();
    const base = sha(Buffer.concat([Buffer.from(await realpath(work)), adminHash]));
    const actorBinding = "slrc_" + sha(base + ":Admin");
    assert.equal(operation.binding, "slrc_" + sha(Buffer.concat([Buffer.from(actorBinding), Buffer.from(":queue:"), adminHash])));
    assert.equal(key, hashJson(["operator", operation.binding, request.idempotencyKey]));
    assert.equal(operation.fingerprint, hashJson(["slow", request.planId, request.confirmationId,
      request.confirmationResponse, request.expectedRevision]));
    const opid = operation.operation.operationId;
    for (const item of [head, receipt]) {
      const again = await physical(dir, item === head ? "state.json" : "accepted.json", held);
      assert(again.stat.dev === item.stat.dev && again.stat.ino === item.stat.ino && again.bytes.equals(item.bytes));
    }
    await active.finish("K");
    active = null;
    assert.equal(await pending, "lost");
    while (held.length) await held.pop().close();

    active = owner("resume", join(bin, "lasso-gateway"), normalDigest, args,
      {...env, LASSO_SUPERVISED_HTTP:"resume-v1"}, Buffer.concat([randomBytes(32), previous]));
    api = await active.ready;
    await active.message("R");
    const recovered = await call("/api/operator/v2/operations/" + opid);
    assert.equal(recovered.operation.status, "unknown_after_crash");
    assert.deepEqual(await call(execute, 200, request), {kind:"accepted", operation:recovered.operation});
    const remaining = await call(queue + "?serviceId=slow");
    assert.equal(remaining.rows[0].status, "open");
    for (const action of ["preview", "acknowledge"]) {
      const denied = await call(queue + "/" + remaining.rows[0].rowId + "/" + action, 409,
        {expectedRevision:remaining.sourceRevision});
      assert.equal(denied.error, "reconciliation_required");
    }
    const state = JSON.parse(await readFile(join(work, ".service-lasso/native-state/state.json"), "utf8"));
    assert.equal(state.documents["lifecycle-v1"].launches.slow, undefined);
    await active.finish("X");
    active = null;
    clean = true;
  } finally {
    while (held.length) await held.pop().close();
    if (active) await active.abandon();
    if (clean) await rm(root, {recursive:true, force:true});
    else console.error("generated fixture retained");
  }
  console.log(JSON.stringify({ok:true, postcommitControl:true, replay:true}));
} catch {
  console.error("queue control refused");
  process.exitCode = 1;
}
