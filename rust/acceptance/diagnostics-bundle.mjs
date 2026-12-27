import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { randomBytes } from "node:crypto";
import { mkdir, mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { isAbsolute, join } from "node:path";
import { fixture } from "./http-fixtures.mjs";
const bin = process.argv[2];
assert.ok(isAbsolute(bin));
const root = await mkdtemp(join(tmpdir(), "lasso-bundle-")),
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
  bundle = "/api/diagnostics/bundle";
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
  if (route.startsWith(bundle) && res.ok)
    assert.equal(res.headers.get("cache-control"), "no-store");
  const value = JSON.parse(text);
  return value.data ?? value;
}
try {
  await mkdir(join(services, "demo"), { recursive: true });
  await writeFile(
    join(services, "demo", "service.json"),
    JSON.stringify({
      id: "demo",
      name: "Demo",
      executable: join(bin, "lasso-process-fixture"),
      args: ["bundle-output"],env:{DEMO_PASSWORD:"private-note"},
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
  const selected=bundle+"?serviceId=demo";
  const unread=async()=> (await call(counts)).inbox.counts.unread;
  assert.equal(await unread(),0);
  await call(bundle,403,undefined,observer);
  await call(bundle,401,undefined,"bad-token");
  await call(bundle,400,{},admin,"POST");
  for(const selector of ["serviceId=","serviceId=demo&serviceId=demo","serviceId=..","serviceId=%2F","other=demo"])
    await call(bundle+"?"+selector,400);
  await call(bundle+"?serviceId=unknown",404);
  assert.equal(await unread(),0);
  const baseline=await call(bundle);
  assert.deepEqual(baseline.scope,{kind:"baseline",serviceId:null});
  assert.equal(baseline.runtime.serviceCount,1);
  assert.equal(baseline.services[0].logs,null);
  assert.equal(baseline.services[0].updates,null);
  assert.deepEqual(baseline.services[0].manifest.envKeys,["DEMO_PASSWORD"]);
  assert.equal(await unread(),1);
  await call("/api/services/demo/start",200,{confirm:true},admin,"POST");
  for(let i=0;i<100;i++){
    if((await call("/api/logs/read?service=demo")).totalLines===3)break;
    await new Promise(resolve=>setTimeout(resolve,30));
  }
  const report=await call(selected);
  assert.deepEqual(report.scope,{kind:"service",serviceId:"demo"});
  assert.equal(report.services[0].lifecycle.running,true);
  assert.deepEqual(report.services[0].logs.map(row=>row.lines),[["split output","token=[REDACTED]"],["diagnostic"]]);
  assert.equal(await unread(),2);
  await child.close();child=null;
  await start();
  assert.equal(await unread(),2);
  assert.equal((await call(path+"?filter=all&limit=10")).rows.length,2);
  done=true;
} finally {
  if(child)await child.close();
  if(done)await rm(root,{recursive:true,force:true});
  else console.error("Retained generated fixture",root);
}
console.log(JSON.stringify({ok:true,observations:2,reopened:true,refusals:9}));
