// Standalone doctor effects against the pinned real Broker in an isolated root.
import assert from 'node:assert/strict';
import {execFileSync} from 'node:child_process';
import {mkdir,writeFile,readFile} from 'node:fs/promises';
import {join} from 'node:path';
import {fileURLToPath} from 'node:url';
import {randomBytes} from 'node:crypto';
import {runSetupAcceptance} from './setup.mjs';
const bin=process.argv[2];
let catalog,root;
const wait=ms=>new Promise(resolve=>setTimeout(resolve,ms));
const count=async()=> (await readFile(join(catalog,'api/invocations'),'utf8').catch(error=>{if(error.code==='ENOENT')return '';throw error;})).split('\n').filter(Boolean).length;
const snapshot=async()=>JSON.parse(await readFile(join(root,'.service-lasso/native-state/state.json'),'utf8'));
const result=await runSetupAcceptance(bin,{
  async onCatalog(source){
    ({catalog,root}=source);
    const service=join(catalog,'api'),program=join(catalog,'..','doctor-program');
    await mkdir(service);
    execFileSync(process.env.RUSTC??'rustc',['--edition=2024',fileURLToPath(new URL('../core/tests/fixtures/doctor_program.rs',import.meta.url)),'-o',program],{stdio:'inherit'});
    await writeFile(join(service,'service.json'),JSON.stringify({id:'api',name:'Generated doctor Broker proof',executable:program,args:['success'],autostart:false,doctor:{enabled:true,steps:[{name:'bounded first',command:program,args:['sleep'],timeoutSeconds:1,failurePolicy:'warn'},{name:'forbidden continuation',command:program,args:['success'],timeoutSeconds:2,failurePolicy:'block'}]}}));
  },
  async onInitialized({api,admin,stopBroker,startBroker}){
    try {
    const call=async(path,body,status=200)=>{
      const response=await fetch(api+path,{method:body===undefined?'GET':'POST',headers:{'x-service-lasso-admin-token':admin,'content-type':'application/json'},...(body===undefined?{}:{body:JSON.stringify(body)}),signal:AbortSignal.timeout(15000)});
      const text=await response.text();assert.equal(response.status,status,path);for(const privateValue of [root,admin,'PRIVATE'])assert.ok(!text.includes(privateValue));
      const value=JSON.parse(text);return value.data??value;
    };
    const base='/api/operator/v2/services/api/';
    const definition=(await call(base+'lifecycle-availability')).definitionRevision;
    const preview=()=>call(base+'preview',{actionId:'service_recovery_doctor',definitionRevision:definition,expectedRevision:definition});
    const execution=plan=>({planId:plan.planId,expectedRevision:plan.expectedRevision,idempotencyKey:randomBytes(32).toString('hex'),confirmationId:plan.confirmation.id,confirmationResponse:plan.confirmation.phraseKey});
    const plan=await preview(),before=(await snapshot()).generation;
    await stopBroker();
    const offline=await call(base+'recovery?limit=25');assert.equal(offline.doctor.availability.available,false);assert.equal(offline.doctor.expectedRevision,null);
    await call(base+'preview',{actionId:'service_recovery_doctor',definitionRevision:definition,expectedRevision:definition},422);
    await call(base+'execute',execution(plan),409);
    assert.equal(await count(),0);assert.equal((await snapshot()).generation,before);
    await startBroker();
    const body=execution(await preview());
    let operation=(await call(base+'execute',body)).operation;
    const deadline=Date.now()+15000;
    while(await count()===0){assert.ok(Date.now()<deadline);await wait(10);}
    await stopBroker();
    while(['queued','running'].includes(operation.status)){assert.ok(Date.now()<deadline);await wait(30);operation=(await call('/api/operator/v2/operations/'+operation.operationId)).operation;}
    assert.equal(operation.status,'failed');assert.equal(await count(),1);
    assert.deepEqual((await call(base+'execute',body)).operation,operation);
    const records=Object.values((await snapshot()).documents['doctor-runs-v1']);
    assert.equal(records.length,1);assert.equal(records[0].status,'failed');assert.equal(records[0].completedSteps,1);assert.equal(records[0].timedOutSteps,1);assert.equal(records[0].blocked,true);
    await startBroker();
    assert.deepEqual((await call(base+'execute',body)).operation,operation);assert.equal(await count(),1);
    } catch(error) { console.error(error); throw error; }
  }
});
assert.equal(result.ok,true,JSON.stringify(result));
console.log(JSON.stringify({ok:true,scope:'standalone-doctor-real-broker-fences',proved:['offline admission has no effect or generation write','Broker loss before continuation commits failed receipt','replay remains terminal after Broker restart without another process'],limits:['generated local Linux workspace','standalone execution only; implicit restart hooks remain refused']}));
