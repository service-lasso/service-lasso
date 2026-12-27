import {checkHistory} from "./offline-history.mjs";
import {accounting,refuseLive} from "./offline-accounting.mjs";
// Real queue actions in a new native owner. No HTTP seed route.
import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import { randomBytes } from "node:crypto";
import {
  mkdir,
  mkdtemp,
  rm,
  rmdir,
  writeFile,
  readFile,
} from "node:fs/promises";
import { tmpdir } from "node:os";
import { isAbsolute, join } from "node:path";
import { createInterface } from "node:readline";
import { createServer } from "node:net";
import { once } from "node:events";
import { setTimeout as delay } from "node:timers/promises";
import { bounded, fixture } from "./http-fixtures.mjs";
import { operatorV2ActionFromPhrase } from "../../dist/server/operator-v2.js";
import { projectQueue } from "../../dist/server/operator-v2-projections.js";
const bin = process.argv[2];
assert.ok(isAbsolute(bin));
const root = await mkdtemp(join(tmpdir(), "lasso-queue-review-")),
  work = join(root, "work"),
  services = join(root, "services");
const admin = randomBytes(32).toString("hex"),
  observer = randomBytes(32).toString("hex");
const env = {
  PATH: "",
  HOME: root,
  SERVICE_LASSO_API_TOKEN: admin,
  LASSO_OBSERVER_TOKEN: observer,
};
const path = "/api/operator/v2/queue",
  record = "/api/operator/actions/record",
  query = "?status=all&limit=1";
let api,
  child,
  done = false;
async function start(previous) {
  child = fixture(
    join(bin, "lasso-gateway"),
    [
      work,
      services,
      join(bin, "lasso-process-custodian"),
      join(bin, "lasso-api"),
    ],
    previous?{...env,LASSO_SUPERVISED_HTTP:"resume-v1"}:env,
    previous?{privateInput:Buffer.concat([randomBytes(32),previous])}:{},
  );
  api = await child.ready;
}
import { projectAudit } from "../../dist/server/operator-v2-projections.js";
async function checkReviews(expected) {
  const raw=await call("/api/audit",200,undefined,observer);
  const projected=await call("/api/operator/v2/audit",200,undefined,observer);
  assert.deepEqual(projected.rows,projectAudit(raw.events,new URLSearchParams()));
  for(const action of expected) assert.ok(projected.rows.some(row=>row.action===action&&row.status==="success"&&row.integrity==="verified"),action);
  for(const event of raw.events.filter(e=>e.action.startsWith("operator."))) {
    assert.ok(!("key" in event || "metadata" in event));
  }
}
async function call(
  route,
  status = 200,
  body,
  token = admin,
  method = body ? "POST" : "GET",
) {
  const res = await fetch(api + route, {
    method,
    headers: {
      authorization: "Bearer " + token,
      ...(body ? { "content-type": "application/json" } : {}),
    },
    body: body && JSON.stringify(body),
    signal: AbortSignal.timeout(10000),
  });
  const text = await res.text();
  assert(
    ![root, admin, observer, "private-note"].some((v) => text.includes(v)),
  );
  assert.equal(res.status, status, route + " " + text.slice(0, 160));
  if (route.startsWith("/api/operator/v2/") && res.ok)
    assert.equal(res.headers.get("cache-control"), "no-store");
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
  await mkdir(join(services, "slow"), { recursive: true });
  await writeFile(
    join(services, "slow", "service.json"),
    JSON.stringify({
      id: "slow",
      name: "Slow",
      executable: join(bin, "lasso-process-fixture"),
      args: ["leaf", "127.0.0.1:${SERVICE_PORT}"],
      ports: { service: port },
      healthchecks: [
        { type: "tcp", port: "${SERVICE_PORT}", start_period: 2500 },
      ],
    }),
  );
  await mkdir(join(services, "demo"), { recursive: true });
  await writeFile(
    join(services, "demo", "service.json"),
    JSON.stringify({
      id: "demo",
      name: "Demo",
      executable: join(bin, "lasso-process-fixture"),
      args: ["sleep"],
    }),
  );
  await writeFile(
    join(root, "UPDATE-HTTP-FIXTURE"),
    "generated-update-http-v1\n",
  );
  assert.equal(
    spawnSync(join(bin, "examples", "update-http-fixture"), [work], { env })
      .status,
    0,
  );
  await start();
  const make = (kind, serviceId = "demo") => ({
    dedupeKey: "demo:" + kind,
    source: { kind, serviceId, reference: "check" },
    title: "Queue",
    severity: "warning",
    summary: "Needs review",
    evidence: [{ label: "proof", value: "token=private-note" }],
  });
  const exec = "/api/operator/v2/services/demo/execute",
    op = "/api/operator/v2/operations/";
  await call(path, 503);
  const discovery = await call(
    "/api/operator/v2/discovery?metadata=cas&mutations=cas&plans=queue",
  );
  for (const id of [
    "read_queue",
    "queue_plan_execute",
    "queue_acknowledge",
    "queue_defer",
  ])
    assert.equal(
      discovery.capabilities.find((c) => c.id === id)?.availability.available,
      true,
    );
  await mkdir(join(work, ".state"), { recursive: true });
  const legacy = join(work, ".state", "operator-actions.json");
  await writeFile(legacy, "{}");
  await call(record, 503, make("manual"));
  await rm(legacy);
  await rmdir(join(work, ".state"));
  await call(record, 403, make("manual"), observer);
  await call(record, 400, { ...make("manual"), extra: true });
  await call(record, 200, make("manual"));
  const { queue } = await call(record, 200, make("blocked_start"));
  assert.equal(queue.items.length, 2);
  const first = await call(path + query),
    cursor = path + query + "&cursor=" + first.nextCursor;
  assert.ok(first.nextCursor);
  const second = await call(cursor);
  assert.equal(second.nextCursor, null);
  assert.equal(second.expiresAt, first.expiresAt);
  assert.deepEqual(
    first.rows.concat(second.rows),
    projectQueue(queue.items, new URLSearchParams(query)),
  );
  await call(cursor, 409, undefined, observer);
  await call(cursor.replace("all", "open"), 409);
  const row = queue.items[0].id,
    preview = path + "/" + row + "/preview",
    manual = path + "/" + queue.items[1].id;
  const ticket = { expectedRevision: first.sourceRevision };
  await call(preview, 403, ticket, observer);
  await call(preview, 409, {
    expectedRevision: (await call(path + query, 200, undefined, observer))
      .sourceRevision,
  });
  await call(manual + "/preview", 409, ticket);
  await call(manual + "/defer", 422, {
    ...ticket,
    deferredUntil: "2000-01-01T00:00:00Z",
  });
  const stale = await call(preview, 200, ticket);
  const submission = (p) => ({
    planId: p.planId,
    confirmationId: p.confirmation.id,
    confirmationResponse: p.confirmation.phraseKey,
    expectedRevision: p.expectedRevision,
    idempotencyKey: randomBytes(16).toString("hex"),
  });
  const deferred = await call(manual + "/defer", 200, {
    ...ticket,
    deferredUntil: new Date(Date.now() + 60000).toISOString(),
  });
  assert.equal(deferred.status, "deferred");
  await call(exec, 409, submission(stale));
  await call(manual + "/acknowledge", 409, ticket);
  const review = await call(path + "?status=deferred");
  assert.equal(
    (
      await call(manual + "/acknowledge", 200, {
        expectedRevision: review.sourceRevision,
      })
    ).status,
    "acknowledged",
  );
  const fresh = await call(path);
  await checkReviews(["operator.action.record","operator.action.defer","operator.action.acknowledge"]);
  const plan = await call(preview, 200, {
    expectedRevision: fresh.sourceRevision,
  });
  assert.deepEqual(plan.effects, ["start_runtime", "acknowledge_queue"]);
  assert.equal(plan.actionId, "queue_plan_execute");
  assert.match(plan.confirmation.phraseKey, /^confirm queue-plan-execute [0-9a-f]{32}$/);
  assert.equal(operatorV2ActionFromPhrase(plan.confirmation.phraseKey), plan.actionId);
  const body = submission(plan);
  await call(exec, 409, {
    ...body,
    confirmationResponse: body.confirmationResponse.replace("-execute ", " "),
  });
  await call(exec, 409, { ...body, confirmationResponse: "wrong" });
  await call(exec, 403, body, observer);
  const accepted = await call(exec, 200, body);
  assert.equal(accepted.operation.status, "succeeded");
  assert.equal(accepted.operation.actionId, "queue_plan_execute");
  assert.equal(accepted.operation.cancellationSupported, false);
  const details = op + accepted.operation.operationId;
  assert.deepEqual((await call(details)).operation, accepted.operation);
  assert.equal((await call(details + "/cancel", 200, {})).status, "too_late");
  const pid = async () =>
    (await call("/api/dashboard/services/demo")).service.runtimeHealth.pid;
  const before = await pid();
  assert.ok(before > 0);
  assert.deepEqual(await call(exec, 200, body), accepted);
  assert.equal(await pid(), before);
  assert.deepEqual((await call(path)).rows, []);
  assert(await child.close());
  child = null;
  await start();
  assert.deepEqual(await call(exec, 200, body), accepted);
  assert.deepEqual((await call(details)).operation, accepted.operation);
  assert.equal((await call(path + "?status=acknowledged")).rows.length, 2);
  await checkReviews(["operator.action.record","operator.action.defer","operator.action.acknowledge"]);
  const reopened = await call(record, 200, make("blocked_start"));
  assert.equal(reopened.queue.items[0].status, "open");
  assert.equal(reopened.queue.acknowledgementHistory.length, 2);
  refuseLive(bin,work);
  assert(await child.close());
  child = null;
  await accounting(bin,work,"queue",process.argv[3]);
  await checkHistory(bin,work,false);
  const owner = spawn(
    join(bin, "lasso-gateway"),
    [
      work,
      services,
      join(bin, "lasso-process-custodian"),
      join(bin, "lasso-api"),
    ],
    { env:{...env,LASSO_SUPERVISED_HTTP:"start-v1"}, stdio: ["pipe", "pipe", "inherit"] },
  );
  const exited = once(owner, "close");
  const previous=randomBytes(32);
  owner.stdin.write(previous);
  const lines = createInterface({ input: owner.stdout });
  const state = async () =>
    JSON.parse(
      await readFile(
        join(work, ".service-lasso/native-state/state.json"),
        "utf8",
      ),
    ).documents;
  let interrupted, opid;
  try {
    const ready = await bounded(once(lines, "line"), 10000, null);
    assert.ok(ready);
    api = JSON.parse(ready[0]).api;
    const queued = await call(record, 200, {
      ...make("blocked_start", "slow"),
      dedupeKey: "slow",
    });
    const target = path + "/" + queued.queue.items[0].id + "/preview";
    const selected = await call(path + "?serviceId=slow");
    interrupted = submission(
      await call(target, 200, { expectedRevision: selected.sourceRevision }),
    );
    const pending = call(exec.replace("demo", "slow"), 200, interrupted).then(
      () => "unexpected",
      () => "lost",
    );
    for (let n = 0; n < 500; n++) {
      const docs = await state();
      if (
        docs["lifecycle-v1"].phase === "ownership_persisted" &&
        docs["lifecycle-v1"].pending === "slow"
      ) {
        opid = Object.values(docs["operator-operations-v1"]).find(
          (r) =>
            r.operation.status === "running" &&
            r.operation.serviceId === "slow",
        )?.operation.operationId;
        break;
      }
      await delay(10);
    }
    assert.ok(opid, "owner must have durable claim and real child");
    assert(owner.kill("SIGKILL"));
    assert.deepEqual(await bounded(exited, 10000, null), [null, "SIGKILL"]);
    assert.equal(await pending, "lost");
  } finally {
    lines.close();
    if (owner.exitCode === null && owner.signalCode === null) {
      owner.kill("SIGKILL");
      await bounded(exited, 10000, null);
    }
  }
  await start(previous);
  const recovered = await call(op + opid);
  assert.equal(recovered.operation.status, "unknown_after_crash");
  assert.deepEqual(await call(exec.replace("demo", "slow"), 200, interrupted), {
    kind: "accepted",
    operation: recovered.operation,
  });
  const remaining = await call(path + "?serviceId=slow");
  assert.equal(remaining.rows[0].status, "open");
  for (const op of ["preview", "acknowledge"]) {
    const denied = await call(
      path + "/" + remaining.rows[0].rowId + "/" + op,
      409,
      { expectedRevision: remaining.sourceRevision },
    );
    assert.equal(denied.error, "reconciliation_required");
  }
  assert.equal((await state())["lifecycle-v1"].launches.slow, undefined);
  assert(await child.close());
  child = null;
  done = true;
} finally {
  if (child) await child.close();
  if (done) await rm(root, { recursive: true, force: true });
  else console.error("retained generated workspace", root);
}
console.log(
  JSON.stringify({
    ok: true,
    reference: true,
    defer: true,
    acknowledge: true,
    started: true,
    replay: true,
    reopen: true,
    interrupted: true,
  }),
);
