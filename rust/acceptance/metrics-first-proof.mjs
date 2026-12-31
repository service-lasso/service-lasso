import { runSetupAcceptance } from './setup.mjs';
import assert from 'node:assert/strict';
import { readFile, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
let epoch;
const result = await runSetupAcceptance(process.argv[2], {
 onCatalog: async ({catalog}) => { const file=join(catalog,'demo/service.json'); const manifest=JSON.parse(await readFile(file)); manifest.args=['capture']; await writeFile(file,JSON.stringify(manifest)); },
 onInitialized: async ({api,observer,admin}) => {
  const read = token => fetch(api+'/api/metrics',{headers:{authorization:'Bearer '+token}});
  let res=await read(observer); assert.equal(res.status,503); assert.equal((await res.json()).source.reason,'producer_uninitialized');
  res=await fetch(api+'/api/runtime/auth/local',{method:'POST',headers:{'content-type':'application/json',origin:api},body:JSON.stringify({method:'token',token:admin})}); assert.equal(res.status,200); const session=(await res.json()).session.token;
  res=await read(observer); assert.equal(res.status,200); let row=(await res.json()).services.find(x=>x.serviceId==='demo'); assert.equal(row.process.launchCount,0); epoch=row.provenance.epoch;
  const action=async name=>{const r=await fetch(api+'/api/services/demo/'+name,{method:'POST',headers:{'content-type':'application/json','x-service-lasso-admin-token':session,origin:api},body:JSON.stringify({confirm:true})}); assert.equal(r.status,200, name);};
  await action('start'); await new Promise(r=>setTimeout(r,200)); res=await read(observer); assert.equal(res.status,200); row=(await res.json()).services.find(x=>x.serviceId==='demo'); assert.equal(row.process.launchCount,1); assert.equal(row.logs.current.stdoutLines,2); assert.equal(row.logs.current.stderrLines,1);
  await action('stop'); res=await read(observer); assert.equal(res.status,200); row=(await res.json()).services.find(x=>x.serviceId==='demo'); assert.equal(row.process.stopCount,1); assert.equal(row.process.launchCount,1);
 },
 onRestart: async ({api,observer}) => {const r=await fetch(api+'/api/metrics',{headers:{authorization:'Bearer '+observer}}); assert.equal(r.status,200); const row=(await r.json()).services.find(x=>x.serviceId==='demo'); assert.equal(row.provenance.epoch,epoch); assert.equal(row.process.launchCount,1); assert.equal(row.process.stopCount,1);}
 });
console.log(JSON.stringify(result)); process.exitCode=Number(!result.ok);
