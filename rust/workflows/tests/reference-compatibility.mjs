import assert from 'node:assert/strict';
import { readFile, readdir } from 'node:fs/promises';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import { buildManagedWorkflowRegistry } from '../../../dist/runtime/workflows/registry.js';
const binary = path.resolve(process.argv[2]);
function native(request) {
  const result=spawnSync(binary, [], {input: JSON.stringify(request),encoding:'utf8',maxBuffer:16*1024*1024});
  assert.equal(result.status,0,result.stderr);
  const response=JSON.parse(result.stdout);
  assert.ok(response.Ok,JSON.stringify(response)); return response.Ok;
}
let cases=0;
function compare(services) {
  const expected=buildManagedWorkflowRegistry(services);
  const actual=native({operation:'registry',services,generatedAt:expected.generatedAt});
  assert.deepEqual(actual,JSON.parse(JSON.stringify(expected))); cases++;
}
async function manifests(root) {
  const found=[];
  for (const entry of await readdir(root,{withFileTypes:true})) {
    const name=path.join(root,entry.name);
    if (entry.isDirectory()) found.push(...await manifests(name));
    else if(entry.name==='service.json') {
      const manifest=JSON.parse(await readFile(name,'utf8'));
      found.push({manifest,manifestPath:name,serviceRoot:path.dirname(name)});
    }
  }
  return found;
}
const real=await manifests('services');
compare(real);
// Current catalog may contain no schedules; add a disposable schedule to each
// real action so manifest IDs, metadata and steps exercise nonempty projection.
const scheduled=structuredClone(real);
for(const service of scheduled) for(const action of Object.values(service.manifest.actions??{})) action.schedules={...action.schedules,fixture:{cron:"0 0 * * *",parameters:{fixture:true}}};
compare(scheduled);
const action={label:'Action',steps:[{id:'first',actionId:'a /?#',run:'always',parameters:{b:1e-7,a:1.0,z:1e21}},{id:'second',actionId:'b',condition:'result.ok',parameters:{x:null}}],schedules:{z:{cron:'0 * * * *',parameters:{'😀':1,'\uE000':2,n:1.25},timezone:'UTC',concurrencyPolicy:'skip-if-running',failurePolicy:'retry'},off:{enabled:false,cron:'0 0 * * *'},a:{label:'A',cron:'* * * * *'}}};
const ids=['a','A','a-b','a_b','@a','é','z','a.b','中'];
const synthetic=ids.map(id=>({manifest:{id,name:id,version:'1',actions:{workflow:action,empty:{steps:[],schedules:{default:{cron:'* * * * *'}}},simple:{schedules:{daily:{cron:'0 0 * * *'}}}}},manifestPath:`services/${id}/service.json`,serviceRoot:`services/${id}`}));
compare(synthetic);
compare([...synthetic].reverse());
compare([...synthetic,{...synthetic[0],manifest:{...synthetic[0].manifest,enabled:false}}]);
compare([]);
// Real service action graphs are inputs to the planner; unsupported condition languages
// and existing recursive/invalid references must fail visibly, never execute.
let planned=0,denied=0;
for(const service of real) for(const actionId of Object.keys(service.manifest.actions??{})) {
  const result=spawnSync(binary,[],{input:JSON.stringify({operation:'plan',service,actionId,parameters:{}}),encoding:'utf8'});
  assert.equal(result.status,0,result.stderr);
  const response=JSON.parse(result.stdout);
  if(response.Ok) {assert.equal(response.Ok.executable,false);planned++;}
  else {assert.equal(typeof response.Err.code,'string');denied++;}
}
console.log(`Reference registry parity: ${cases} cases, ${real.length} real manifests; ${planned} real action plans, ${denied} explicit denials.`);

// Discovery checks field count. Execution additionally validates values.
const {validateServiceManifest}=await import('../../../dist/runtime/discovery/validateManifest.js');
for(const [cron,fields,admitted] of [
  ['0 3 * * *',true,true],['*/5 * * * * *',true,true],['1,12,57 15 9 * JAN MON-FRI',true,true],
  ['@daily',false,false],['0 0 * * * * 2027',false,false],['* * * *',false,false],
  ['60 * * * * *',true,false],['*/0 * * * * *',true,false],
]){
  const manifest={id:'scheduled-service',name:'Fixture',description:'Calendar proof',executable:process.execPath,
    actions:{backup:{label:'Backup',mode:'workflow',schedules:{daily:{cron,timezone:'UTC'}}}}};
  let discovered;
  try{discovered=validateServiceManifest(manifest,'service.json').actions.backup.schedules.daily.cron;}
  catch(error){assert.match(error.message,/5- or 6-field cron expression/);}
  assert.equal(discovered===cron,fields,cron);
  const result=spawnSync(binary,[],{input:JSON.stringify({operation:'calendar',cron}),encoding:'utf8'});
  assert.equal(result.status,0,result.stderr);
  assert.deepEqual(JSON.parse(result.stdout),{admitted},cron);
}
console.log('Calendar field-count comparison and strict execution checks passed (8 cases)');
