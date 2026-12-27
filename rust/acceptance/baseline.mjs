// Compare actual reference graph and CLI predicates to read-only native decisions.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, mkdirSync, writeFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import {
  DEFAULT_BASELINE_SERVICE_IDS as ids, shouldStartService,
  serviceArtifactSupportsHostPlatform, isSetupBootstrapService,
} from "../../dist/runtime/cli/bootstrap.js";
import { createServiceRegistry, DependencyGraph } from "../../dist/runtime/manager/DependencyGraph.js";
import { discoverServices } from "../../dist/runtime/discovery/discoverServices.js";
import { listSetupStepIds } from "../../dist/runtime/setup/steps.js";
import { isProviderRole } from "../../dist/runtime/roles.js";

const ready = {installed:true, configured:true};
const checked = {...ready, setupChecked:true};
const states = [{}, {installed:true}, ready, checked, {...checked, running:true},
  {...checked, managed:true}, {...checked, artifactCommand:true}]
  .flatMap(s => [[s,true],[s,false]]);
function next(service, s, blocked) {
  const m = service.manifest;
  if (m.enabled === false && !isProviderRole(m)) return "Disabled";
  if (!serviceArtifactSupportsHostPlatform(service)) return "Unsupported";
  if (!s.installed) return "Install";
  if (!s.configured) return "Configure";
  if (!s.setupChecked && listSetupStepIds(service).length) return "Setup";
  if (s.running || s.managed) return "Running";
  if (blocked && !isSetupBootstrapService(m.id)) return "AwaitSetup";
  if (isProviderRole(m)) return "Provider";
  return shouldStartService(service, {installArtifacts:{artifact:{command:s.artifactCommand}}}) ? "Start" : "NoCommand";
}
function run(root) {
  const r = spawnSync(process.argv[2], [root], {input:JSON.stringify(states), encoding:"utf8"});
  assert.ifError(r.error);
  return r;
}
const seen = new Set();
function compare(root, services) {
  const registry = createServiceRegistry(services);
  const order = new DependencyGraph(registry).getGlobalStartupOrder().filter(id => ids.includes(id));
  assert.equal(order.length, ids.length);
  const r = run(root);
  assert.equal(r.status, 0, r.stderr);
  const expected = order.map(id => [id, states.map(([s,b]) => next(registry.getById(id),s,b))]);
  assert.deepEqual(JSON.parse(r.stdout), expected);
  for (const [,row] of expected) for (const action of row) seen.add(action);
}
const checkout = resolve("services");
compare(checkout, await discoverServices(checkout));
for (const mode of ["mixed","missing","cycle","unknown"]) {
  const root = mkdtempSync(join(tmpdir(),"baseline-"));
  try {
    const services = [...ids,"outside"].map(id => ({manifest:{id,name:id}}));
    const row = id => services.find(s=>s.manifest.id===id).manifest;
    row("@cli").enabled=false;
    Object.assign(row("@node"), {enabled:false,role:"provider"});
    row("@traefik").artifact={platforms:{[""+process.platform+"-"+process.arch]:false,default:{}}};
    row("@java").setup={steps:{prepare:{}}};
    row("@nginx").depend_on=["outside"];
    row("outside").depend_on=[mode==="cycle"?"@nginx":mode==="unknown"?"absent":"@localcert"];
    row("@serviceadmin").executable="admin";
    if (mode==="missing") services.splice(0,1);
    for(const {manifest:m} of services) {
      mkdirSync(join(root,m.id));
      writeFileSync(join(root,m.id,"service.json"),JSON.stringify(m));
    }
    if(mode==="mixed") compare(root,services);
    else {
      const result=run(root);
      assert.equal(result.status,1,result.stderr);
      assert.equal(result.stdout,"");
      if(mode!=="missing") assert.throws(()=>new DependencyGraph(createServiceRegistry(services)).getGlobalStartupOrder());
      else assert(ids.some(id=>!services.some(s=>s.manifest.id===id)));
    }
  } finally { rmSync(root,{recursive:true,force:true}); }
}
assert.equal(seen.size,10);
console.log(JSON.stringify({decisions:2*states.length*ids.length,steps:[...seen],refusals:3}));
