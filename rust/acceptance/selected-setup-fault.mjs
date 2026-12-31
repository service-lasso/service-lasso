import assert from 'node:assert/strict';
import {spawn,spawnSync} from 'node:child_process';
import {randomBytes,createHash} from 'node:crypto';
import {mkdtemp,mkdir,writeFile,readFile} from 'node:fs/promises';
import {join,resolve} from 'node:path';
import {tmpdir} from 'node:os';
import {once} from 'node:events';
import {createInterface} from 'node:readline';
import {setTimeout as delay} from 'node:timers/promises';
import {bounded} from './http-fixtures.mjs';
const bin=resolve(process.argv[2]), root=await mkdtemp(join(tmpdir(),'setup-interrupt-')),work=join(root,'work'),catalog=join(root,'catalog');
const tool=n=>join(bin,n+(process.platform==='win32'?'.exe':'')),token=randomBytes(32).toString('hex'), previous=randomBytes(32);
const env={...Object.fromEntries(['SystemRoot','TEMP','TMP'].filter(k=>process.env[k]).map(k=>[k,process.env[k]])),PATH:'',SERVICE_LASSO_API_TOKEN:token,LASSO_OBSERVER_TOKEN:randomBytes(32).toString('hex')};
assert.equal(spawnSync(tool('state-fixture'),[work,'create'],{env}).status,0);
await mkdir(join(catalog,'setup'),{recursive:true});
const executable=tool('lasso-process-fixture'),pin=createHash('sha256').update(await readFile(executable)).digest('hex');
const manifest={id:'setup',name:'Setup',executable,actions:{extra:{mode:'command',nativeSubcommandsSha256:pin,args:['task-first']}},setup:{nativeSubcommandsSha256:pin,steps:{slow:{executable,args:['wrong-pid'],rerun:'always'}}}};
await writeFile(join(catalog,'setup','service.json'),JSON.stringify(manifest));
async function start(resume){
 const child=spawn(tool('lasso-gateway'),[work,catalog,tool('lasso-process-failed-task-reply-fixture'),tool('lasso-api')],{env:{...env,LASSO_SUPERVISED_HTTP:resume?'resume-v1':'start-v1'},stdio:'pipe'});
 const closed=once(child,'close'); let errors='';child.stderr.on('data',b=>errors+=b); child.stdin.write(resume?Buffer.concat([randomBytes(32),previous]):previous);
 const lines=createInterface({input:child.stdout});const ready=await bounded(Promise.race([once(lines,'line'),closed.then(()=>[])]),20000,[]);assert.ok(ready[0],errors);
 return {child,closed,lines,api:JSON.parse(ready[0]).api};
}
async function call(api,path,body,status=200){const r=await fetch(api+path,{method:body?'POST':'GET',headers:{authorization:'Bearer '+token,...(body?{'content-type':'application/json'}:{})},body:body&&JSON.stringify(body),signal:AbortSignal.timeout(10000)});const t=await r.text();assert.equal(r.status,status,path);return JSON.parse(t).data;}
let owner=await start(false), clean=false;
try {
 const base='/api/operator/v2/services/setup/', form=await call(owner.api,base+'setup-form');
 const preview=await call(owner.api,base+'preview',{actionId:'setup_step_run',definitionRevision:form.definitionRevision,expectedRevision:form.definitionRevision,input:{stepId:'slow',values:{},includeManual:false,force:false}});
 const approval={planId:preview.planId,expectedRevision:preview.expectedRevision,confirmationId:preview.confirmation.id,confirmationResponse:preview.confirmation.phraseKey,idempotencyKey:'setup-interruption'};
 const op=(await call(owner.api,base+'execute',approval)).operation;assert.equal(op.status,'running');
 let receipt;
 for(let n=0;n<500;n++){ receipt=(await call(owner.api,'/api/operator/v2/operations/'+op.operationId)).operation; if(receipt.status==='unknown_after_crash') break; await delay(20); }
 assert.equal(receipt.status,'unknown_after_crash');
 await call(owner.api,'/api/services/setup/actions/extra/runs',{confirm:true},409);
 await call(owner.api,base+'preview',{actionId:'setup_step_run',definitionRevision:form.definitionRevision,expectedRevision:form.definitionRevision,input:{stepId:'slow',values:{},includeManual:false,force:false}},409);
 assert.equal((await call(owner.api,base+'execute',approval)).operation.status,'unknown_after_crash');
 const marker=join(work,'.service-lasso/native-instance.json');const before=await readFile(marker);
 owner.child.stdin.end();const stopped=await bounded(owner.closed,20000,null);assert.ok(stopped && stopped[0]!==0 && stopped[1]===null);owner.lines.close();
 assert.deepEqual(await readFile(marker),before);clean=true;
 console.log(JSON.stringify({ok:true,liveSetupUnknown:true,unrelatedEffectsDenied:true,replayPreserved:true,shutdownRefused:true,markerPreserved:true,qualified:false}));
} finally {if(owner.child.exitCode===null&&owner.child.signalCode===null){owner.child.kill('SIGKILL');await bounded(owner.closed,10000,null)} console.error('retained setup fault root',root);}
