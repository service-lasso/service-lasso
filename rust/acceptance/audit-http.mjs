// Isolated lifecycle projection. Login and non-native legacy history are separate gates.
import { appendAuditEvent } from "../../dist/runtime/audit/store.js";
import { randomBytes } from "node:crypto";
import { mkdir, mkdtemp, rm, writeFile } from "node:fs/promises";
import { join, resolve } from "node:path";
import { tmpdir } from "node:os";
import assert from "node:assert/strict";
import { fixture } from "./http-fixtures.mjs";
const root = await mkdtemp(join(tmpdir(), "audit-rest-"));
const bin = resolve(process.argv[2]),
  tool = (name) => join(bin, "lasso-" + name);
const token = () => randomBytes(32).toString("hex");
const admin = token(),
  observer = token(),
  audit = token(),
  key = token();
const catalog = join(root, "catalog"),
  workspaceRoot = join(root, "reference"),
  work = join(root, "native");
const env = {
  ...Object.fromEntries(
    ["SystemRoot", "WINDIR"]
      .filter((k) => process.env[k])
      .map((k) => [k, process.env[k]]),
  ),
  PATH: "",
  HOME: root,
  USERPROFILE: root,
};
let current, previous;
async function start() {
  current = fixture(
    tool("gateway"),
    [work, catalog, tool("process-custodian"), tool("api")],
    {
      ...env,
      SERVICE_LASSO_API_TOKEN: admin,
      LASSO_OBSERVER_TOKEN: observer,
      LASSO_MCP_AUDIT_TOKEN: audit,
    },
  );
  return current.ready;
}
async function call(api, path, who = admin, method = "GET", status = 200, suffix = "") {
  const res = await fetch(api + "/api/" + path, {
    method,
    headers: {
      ...(who ? { "x-service-lasso-admin-token": who } : {}),
      ...(method === "POST"
        ? {
            "content-type": "application/json",
            "idempotency-key": key + path.split("/").at(-1)+suffix,
          }
        : {}),
    },
    body: method === "POST" ? '{"confirm":true}' : undefined,
    signal: AbortSignal.timeout(10000),
  });
  assert.equal(res.status, status, path);
  const raw = await res.text();
  for (const s of [root, admin, observer, audit, key])
    assert.ok(!raw.includes(s), "sensitive response");
  if ((path.startsWith("audit") || path.startsWith("operator/v2/audit")) && api !== reference)
    assert.equal(res.headers.get("cache-control"), "no-store");
  return JSON.parse(raw);
}
let reference;
try {
  for (const path of [work, workspaceRoot, join(catalog, "demo")])
    await mkdir(path, { recursive: true, mode: 0o700 });
  await writeFile(
    join(catalog, "demo", "service.json"),
    JSON.stringify({
      id: "demo",
      name: "Demo",
      description: "Disposable audit fixture",
      version: "1",
      executable: tool("process-fixture"),
      args: ["sleep"],
    }),
  );
  let api = await start();
  await call(api, "audit", null, "GET", 401);
  await call(api, "audit", audit, "GET", 401);
  await call(api, "audit", admin, "POST", 405);
  assert.equal((await call(api, "audit")).pagination.total, 0);
  const actions = ["configure", "start", "stop"];
  for (const action of actions)
    await call(
      api,
      "services/demo/" + (action === "configure" ? "config" : action),
      admin,
      "POST",
    );
  const full = await call(api, "audit", observer);
  assert.deepEqual(
    full.events.map((e) => e.action),
    actions.toReversed(),
  );
  assert.equal(full.chainStatus, "verified");
  assert.equal(full.rawMaterialReturned, false);
  let sequence = 0;
  for (const row of full.events.toReversed()) {
    assert.equal(row.sequence, ++sequence);
    assert.match(row.eventHash, /^[a-f0-9]{64}$/);
    assert.equal(row.id, "native-effect-" + row.relatedRevisionId);
    assert.equal(row.chainId, "native-runtime");
    assert.equal(row.serviceId, "demo");
    assert.equal(row.outcome, "success");
    await appendAuditEvent({
      workspaceRoot,
      eventId: row.id,
      now: () => new Date(row.timestamp),
      actor: "native-owner",
      source: "native-runtime",
      action: row.action,
      subject: "demo",
      serviceId: "demo",
      outcome: "success",
      statusCode: 200,
      summary: row.action + " success",
      correlationId: row.id,
      relatedRevisionId: row.relatedRevisionId,
    });
  }
  assert.equal(await current.close(), true);
  current = null;
  api = await start();
  assert.deepEqual(await call(api, "audit"), full);
  previous = fixture(
    process.execPath,
    [join(import.meta.dirname, "http-reference.mjs"), workspaceRoot, catalog],
    {
      ...env,
      SERVICE_LASSO_WORKSPACE_ROOT: workspaceRoot,
      SERVICE_LASSO_LOCAL_ADMIN_TOKEN: admin,
    },
  );
  reference = await previous.ready;
  const queries = [
    "",
    "limit=1",
    "limit=2&cursor=1",
    "cursor=3",
    "cursor=900",
    "cursor=-1&limit=0",
    "cursor=1.9&limit=1.4",
    "limit=0x2",
    "limit=900",
    "limit=bad",
    "actor=native-owner",
    "actor=other",
    "query=DeMo",
    "query=Start+SUCCESS",
    "serviceId=demo",
    "serviceId=absent",
    "action=stop&action=start",
    "action=%20start%20",
    "action=&action=start",
    "subjectType=service",
    "source=native-runtime",
    "outcome=failure",
    "outcome=bad",
    "since=" + encodeURIComponent(full.events[1].timestamp),
    "until=" + encodeURIComponent(full.events[1].timestamp),
    "since=z&until=a",
    "action=%C2%85start%C2%85",
    "query=%C2%85start%C2%85",
    "limit=%C2%852%C2%85",
    "action=%EF%BB%BFstart%EF%BB%BF",
    "limit=%EF%BB%BF2%EF%BB%BF",
  ];
  function comparePage({ events, ...page }) {
    return {
      ...page,
      events: events.map(
        ({ chainId, eventHash, previousHash, ...fields }) => fields,
      ),
    };
  }
  for (const q of queries) {
    const path = "audit?" + q;
    const expected = await call(reference, path);
    const actual = await call(api, path, observer);
    assert.deepEqual(comparePage(actual), comparePage(expected), q);
  }
  const route="operator/v2/audit";
  const filters=["","limit=1","limit=0x2","status=success","status=denied","status=failure","filter=all","serviceId=absent","serviceId=demo","action=start","action=stop&status=success"];
  for (const query of filters) {
    const path=route+"?"+query;
    const old=(await call(reference,path)).data;
    const fresh=(await call(api,path,observer)).data;
    assert.deepEqual(fresh.rows,old.rows,query);
    assert.equal(fresh.truncated,old.truncated);
    assert.equal(Boolean(fresh.nextCursor),Boolean(old.nextCursor));
    assert.equal(fresh.snapshotId,fresh.sourceRevision);
  }
  await call(api,route,null,"GET",401);
  await call(api,route,audit,"GET",401);
  for(const query of ["limit=0","limit=26","status=bad","status=all&status=all","cursor=bad","other=x"]){
    for(const base of [reference,api]) await call(base,route+"?"+query,admin,"GET",400);
  }
  const first=(await call(api,route+"?limit=1",observer)).data;
  const next=route+"?limit=1&cursor="+encodeURIComponent(first.nextCursor);
  await call(api,next,admin,"GET",409);
  await call(api,next+"&status=all",observer,"GET",409);
  await call(api,"services/demo/start",admin,"POST",200,"again");
  const second=(await call(api,next,observer)).data;
  assert.equal(second.snapshotId,first.snapshotId);
  assert.equal(second.rows[0].rowId,full.events[1].id);
  assert.equal((await call(api,route)).data.rows.length,4);
  assert.equal(await current.close(),true);
  api=await start();
  await call(api,next,observer,"GET",409);
  assert.equal((await call(api,route)).data.rows.length,4);
  assert.equal(await previous.close(), true);
  previous = null;
  assert.equal(await current.close(), true);
  current = null;
  await rm(root, { recursive: true });
  console.log(
    JSON.stringify({
      restQueries: queries.length, operatorQueries: filters.length,
      effects: actions.length,
      restart: true,
      refusals: 3,
    }),
  );
} catch (error) {
  console.error("Retaining generated lifecycle trial", root);
  throw error;
} finally {
  await Promise.all(
    [current, previous].filter(Boolean).map((child) => child.close()),
  );
}
