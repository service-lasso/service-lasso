import {checkHistory} from "./offline-history.mjs";
// Real, failed service operations in a new native owner. No HTTP seed route.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { randomBytes } from "node:crypto";
import { mkdir, mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { isAbsolute, join } from "node:path";
import { fixture } from "./http-fixtures.mjs";
import { projectInbox } from "../../dist/server/operator-v2-projections.js";
import {listOperatorInboxItems,toServiceAdminInboxView} from "../../dist/runtime/operator/inbox.js";
const bin = process.argv[2];
assert.ok(isAbsolute(bin));
const root = await mkdtemp(join(tmpdir(), "lasso-inbox-review-")),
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
const path = "/api/operator/v2/inbox",
  counts = "/api/operator/inbox/counts",
  query = "?filter=all&limit=2";
let api,
  child,
  done = false;
async function start() {
  child = fixture(
    join(bin, "lasso-gateway"),
    [
      work,
      services,
      join(bin, "lasso-process-custodian"),
      join(bin, "lasso-api"),
    ],
    env,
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
  method = body ? "PATCH" : "GET",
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
async function aliases(hiddenCount,readCount) {
  const adminPath="/api/inbox", operator="/api/operator/inbox";
  const visible=(await call(operator)).inbox.items;
  const hidden=(await call(operator+"?filter=hidden")).inbox.items;
  const all=[...visible,...hidden].sort((a,b)=>b.updatedAt.localeCompare(a.updatedAt));
  assert.equal(all.length,4);
  assert.equal(hidden.length,hiddenCount);
  assert.equal(new Set(all.map(v=>v.id)).size,4);
  assert.equal(all.filter(v=>v.state==="read").length,readCount);
  for(const item of all){
    assert.equal(item.type,"service");
    assert.equal(item.severity,"error");
    assert.equal(item.source,"service");
    assert.equal(item.relatedTarget.serviceId,"demo");
    assert.equal(item.action,null);
    assert.equal(item.details,null);
    assert.equal(item.readAt!==null,item.state==="read");
    assert.equal(item.hiddenAt!==null,item.visibility==="hidden");
    assert.ok(Date.parse(item.updatedAt)>=Date.parse(item.createdAt));
  }
  const state={items:all,updatedAt:all[0].updatedAt};
  for(const spec of [
    {},{filter:"unread"},{filter:"hidden"},{filter:"errors"},{filter:"workflow"},
    {filter:"service",limit:2,cursor:"1"},{type:"error"},{visibility:"hidden"},
    {severity:"error",state:"read"},{source:"service",limit:300},{source:"broker"},
  ]){
    const suffix="?"+new URLSearchParams(spec);
    assert.deepEqual((await call(operator+suffix,200,undefined,observer)).inbox,listOperatorInboxItems(state,spec));
    assert.deepEqual((await call(adminPath+suffix)).inbox,toServiceAdminInboxView(state,spec));
  }
  for(const limit of ["0x10000000000000000","0b1"+"0".repeat(64),"\ufeff1","\u00851","0x+1","0x","0x1"+"0".repeat(256)]) {
    const number=Number(limit);
    const spec={limit:Number.isFinite(number)?Math.trunc(number):undefined};
    const suffix="?"+new URLSearchParams({limit});
    assert.deepEqual((await call(operator+suffix,200,undefined,observer)).inbox,listOperatorInboxItems(state,spec));
    assert.deepEqual((await call(adminPath+suffix)).inbox,toServiceAdminInboxView(state,spec));
  }
  for(const route of [adminPath,operator]){
    await call(route,401,undefined,randomBytes(32).toString("hex"));
    await call(route+"?filter=misspelled",400);
    await call(route+"?limit=0",400);
  }
}
try {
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
  assert.deepEqual((await call(path)).rows, []);
  for (let i = 0; i < 4; i++)
    await call(
      "/api/services/demo/restart",
      409,
      { confirm: true },
      admin,
      "POST",
    );
  const first = await call(path + query);
  assert.equal(first.rows.length, 2);
  await aliases(0,0);
  assert.ok(first.nextCursor);
  const continuation = path + query + "&cursor=" + first.nextCursor;
  await call(continuation, 409, undefined, observer);
  await call(continuation.replace("all", "errors"), 409);
  const second = await call(continuation);
  assert.equal(first.snapshotId, second.snapshotId);
  assert.equal(first.expiresAt, second.expiresAt);
  assert.equal(second.nextCursor, null);
  const rows = first.rows.concat(second.rows);
  assert.equal(new Set(rows.map((r) => r.rowId)).size, 4);
  assert.equal((await call(counts)).inbox.counts.unread, 4);
  for (const r of rows) {
    assert.equal(r.serviceId, "demo");
    assert.equal(r.severity, "error");
    assert.equal(r.kind, "service");
    assert.equal(r.status, "unread");
  }
  const items = rows.map((r) => ({
    ...r,
    id: r.rowId,
    state: r.status,
    type: r.kind,
    relatedTarget: { serviceId: r.serviceId },
  }));
  for (const filter of [
    "all",
    "unread",
    "updates",
    "system",
    "workflow",
    "service",
    "errors",
    "hidden",
  ]) {
    const params = new URLSearchParams({ filter, serviceId: "demo" });
    assert.deepEqual(
      (await call(path + "?" + params)).rows,
      projectInbox(items, params, ["inbox_mark_read", "inbox_set_visibility"]),
    );
  }
  for (const suffix of [
    "?filter=no",
    "?limit=26",
    "?filter=all&filter=errors",
    "?unknown=true",
    "?limit=0",
  ])
    await call(path + suffix, 400);
  const route = path + "/" + rows[0].rowId;
  const edit = { op: "mark_read", expectedRevision: first.sourceRevision };
  const observerPage = await call(path + query, 200, undefined, observer);
  assert.deepEqual(observerPage.rows[0].capabilityIds, []);
  await call(route, 403, edit, observer);
  await call(route, 409, {
    ...edit,
    expectedRevision: observerPage.sourceRevision,
  });
  await call(route, 400, { ...edit, visibility: "hidden" });
  await call(route, 400, { ...edit, extra: "private-note" });
  await call(path + "/nested/" + rows[0].rowId, 404, edit);
  await call(route, 404, {
    ...edit,
    expectedRevision: (await call(path + "?filter=hidden")).sourceRevision,
  });
  assert.equal((await call(route, 200, edit)).status, "read");
  await call(route, 409, edit);
  const fresh = await call(path + query);
  const hidden = await call(route, 200, {
    expectedRevision: fresh.sourceRevision,
    op: "set_visibility",
    visibility: "hidden",
  });
  assert.equal(hidden.visibility, "hidden");
  assert.equal((await call(counts)).inbox.counts.hidden, 1);
  await aliases(1,1);
  await checkReviews(["operator.inbox.mark_read","operator.inbox.set_visibility"]);
  const before = await call(path + "?filter=hidden");
  assert.equal(before.rows[0].status, "read");
  await child.close();
  child = null;
  await start();
  const show = {
    op: "set_visibility",
    visibility: "visible",
    expectedRevision: before.sourceRevision,
  };
  await call(route, 409, show);
  const after = await call(path + "?filter=hidden");
  assert.deepEqual(after.rows, before.rows);
  await aliases(1,1);
  await checkReviews(["operator.inbox.mark_read","operator.inbox.set_visibility"]);
  assert.equal(
    (
      await call(route, 200, {
        ...show,
        expectedRevision: after.sourceRevision,
      })
    ).visibility,
    "visible",
  );
  assert.equal((await call(counts)).inbox.counts.hidden, 0);
  await aliases(0,1);
  await checkReviews(["operator.inbox.mark_read","operator.inbox.set_visibility"]);
  await child.close();
  child = null;
  await checkHistory(bin,work,true);
  done = true;
} finally {
  if (child) await child.close();
  if (done) await rm(root, { recursive: true, force: true });
  else console.error("retained generated workspace", root);
}
console.log(
  JSON.stringify({
    ok: true,
    failedEffects: 4,
    pairedAliasViews: 144,
    filters: 8,
    read: true,
    hidden: true,
    reopened: true,
    visible: true,
  }),
);
