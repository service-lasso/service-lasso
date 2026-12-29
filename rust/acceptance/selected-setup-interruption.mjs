import assert from 'node:assert/strict';
import {spawn,spawnSync} from 'node:child_process';
import {randomBytes,createHash} from 'node:crypto';
import {mkdtemp,mkdir,writeFile,readFile,readdir,rm} from 'node:fs/promises';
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
const manifest={id:'setup',name:'Setup',executable,actions:{extra:{mode:'command',nativeSubcommandsSha256:pin,args:['task-first']}},setup:{nativeSubcommandsSha256:pin,steps:{prepare:{executable,args:['task-first'],outputs:['data/first']},slow:{executable,args:['task-next','hold-after-sync'],depend_on:['prepare'],rerun:'always'}}}};
await writeFile(join(catalog,'setup','service.json'),JSON.stringify(manifest));
async function start(resume){
 const child=spawn(tool('lasso-gateway'),[work,catalog,tool('lasso-process-custodian'),tool('lasso-api')],{env:{...env,LASSO_SUPERVISED_HTTP:resume?'resume-v1':'start-v1'},stdio:'pipe'});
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
 let effect;for(let n=0;n<500;n++){try{const dirs=await readdir(join(work,'.service-lasso/native-state/services/run/setup'));effect=await readFile(join(work,'.service-lasso/native-state/services/run/setup',dirs.find(d=>/^[a-f0-9]{64}$/.test(d)),'data/effects'),'utf8');break;}catch(e){if(e.code!=='ENOENT'&&!(e instanceof TypeError))throw e;}await delay(20)}assert.equal(effect,'x');
 assert.ok(owner.child.kill('SIGKILL'));const exited=await bounded(owner.closed,10000,null);assert.ok(exited && (exited[1]==='SIGKILL' || (process.platform==='win32' && exited[0]!==0)), 'owner exit must be observed');owner.lines.close();
 owner=await start(true);
 const replay=(await call(owner.api,base+'execute',approval)).operation;assert.equal(replay.operationId,op.operationId);assert.equal(replay.status,'unknown_after_crash');
 assert.equal((await call(owner.api,'/api/operator/v2/operations/'+op.operationId)).operation.status,'unknown_after_crash');
 await call(owner.api,'/api/services/setup/actions/extra/runs',{confirm:true},409);
 await call(owner.api,base+'preview',{actionId:'setup_step_run',definitionRevision:form.definitionRevision,expectedRevision:form.definitionRevision,input:{stepId:'prepare',values:{},includeManual:false,force:false}},409);
 await delay(300);const dirs=await readdir(join(work,'.service-lasso/native-state/services/run/setup'));assert.equal(await readFile(join(work,'.service-lasso/native-state/services/run/setup',dirs.find(d=>/^[a-f0-9]{64}$/.test(d)),'data/effects'),'utf8'),'x');
 owner.child.stdin.end();const stopped=await bounded(owner.closed,20000,null);assert.deepEqual(stopped,[0,null]);owner.lines.close();clean=true;
 console.log(JSON.stringify({ok:true,setupOwnerLoss:true,unknownReceipt:true,noDuplicateEffect:true,qualified:false}));
} finally {if(owner.child.exitCode===null&&owner.child.signalCode===null){owner.child.kill('SIGKILL');await bounded(owner.closed,10000,null)} if(clean)await rm(root,{recursive:true,force:true});else console.error('retained setup root',root);}
