// Generated protected workspace: actual exits and automatic recovery.
import assert from 'node:assert/strict';
import { mkdir, readdir, readFile, rename, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { setTimeout as wait } from 'node:timers/promises';
import { runSetupAcceptance } from './setup.mjs';
import { Client } from '@modelcontextprotocol/sdk/client/index.js';
import { StreamableHTTPClientTransport } from '@modelcontextprotocol/sdk/client/streamableHttp.js';
import { randomBytes } from 'node:crypto';
let epoch;
const result=await runSetupAcceptance(process.argv[2],{
  onCatalog: async ({catalog}) => {
    const path=join(catalog,'demo/service.json');
    const base=JSON.parse(await readFile(path));
    for(const id of ['oneshot','database','worker','replay']) {
      await mkdir(join(catalog,id));
      const restartPolicy=id==='oneshot'?{enabled:false}:{enabled:true,onCrash:true,maxAttempts:3,backoffSeconds:0};
      await writeFile(join(catalog,id,'service.json'),JSON.stringify({...base,id,name:id,autostart:false,args:['metrics-controlled'],restartPolicy,...(id==='worker'?{depend_on:['database']}:{})}));
    }
  },
  onInitialized: async ({api,observer,admin,root,lifecycle}) => {
    const login=await fetch(api+'/api/runtime/auth/local',{method:'POST',headers:{'content-type':'application/json',origin:api},body:JSON.stringify({method:'token',token:admin})}); assert.equal(login.status,200);
    const token=(await login.json()).session.token;
    const action=async(id,name)=>{const r=await fetch(api+'/api/services/'+id+'/'+name,{method:'POST',headers:{'content-type':'application/json','x-service-lasso-admin-token':token,origin:api},body:JSON.stringify({confirm:true})}); assert.equal(r.status,200,`${id} ${name}`);};
    const row=async id=>{const r=await fetch(api+'/api/metrics',{headers:{authorization:'Bearer '+observer}}); if(r.status!==200)return null; return (await r.json()).services.find(x=>x.serviceId===id);};
    const end=async(id,code)=>{
      const dir=join(root,'.service-lasso/native-state/services/run',id);
      const runs=(await readdir(dir)).filter(s=>/^[a-f0-9]{64}$/.test(s)); assert.equal(runs.length,1);
      const path=join(dir,runs[0],'end-run'); await writeFile(path+'.pending',String(code),{flag:'wx'}); await rename(path+'.pending',path);
      for(let n=0;n<150;n++){await wait(100); const r=await row(id); if(r && (code===0?r.process.exitCount===1:r.process.restartCount===1))return r;}
      assert.fail(`missing terminal observation for ${id}`);
    };
    const client=new Client({name:'metrics-replay-proof',version:'1.0.0'});
    try {
      await client.connect(new StreamableHTTPClientTransport(new URL('/api/mcp',api),{requestInit:{headers:{authorization:'Bearer '+lifecycle}}}));
      const call=async args=>(await client.callTool({name:'service_lasso_start_service',arguments:{serviceId:'replay',...args}})).structuredContent;
      const preview=await call({confirmationTtlSeconds:30}); assert.equal(preview.status,'preflight');
      const args={execute:true,confirmationId:preview.confirmation.id,confirmationPhrase:preview.confirmation.confirmationPhrase,idempotencyKey:randomBytes(32).toString('hex')};
      assert.equal((await call(args)).status,'succeeded');
      assert.equal((await call(args)).status,'replayed');
      assert.equal((await row('replay')).process.launchCount,1);
    } finally {await client.close();}
    await action('replay','stop');
    await action('oneshot','start'); let r=await end('oneshot',0);
    assert.equal(r.process.running,false); assert.equal(r.process.lastTermination,'exited'); assert.equal(r.logs.current.stderrLines,1); assert.equal(r.logs.current.combinedEntries,2);
    await action('oneshot','stop');
    await action('worker','start');
    r=await end('database',7); assert.equal(r.process.crashCount,1); assert.equal(r.process.launchCount,2); assert.equal(r.process.running,true);
    r=await end('worker',7); assert.equal(r.process.crashCount,1); assert.equal(r.process.launchCount,2); assert.equal(r.process.running,true);
    epoch=r.provenance.epoch; await action('worker','stop');
  },
  onRestart: async ({api,observer}) => {
    const response=await fetch(api+'/api/metrics',{headers:{authorization:'Bearer '+observer}}); assert.equal(response.status,200);
    const rows=(await response.json()).services;
    for(const id of ['database','worker']) {const r=rows.find(x=>x.serviceId===id); assert.equal(r.provenance.epoch,epoch); assert.equal(r.process.crashCount,1); assert.equal(r.process.restartCount,1);}
  },
});
console.log(JSON.stringify({suite:'metrics-lifecycle',ok:result.ok,qualified:false,failures:result.failures})); process.exitCode=Number(!result.ok);
