// Compare generated, explicitly confirmed restart histories with the unchanged reference.
import assert from 'node:assert/strict';
import {execFileSync} from 'node:child_process';
import {mkdtemp,mkdir,writeFile,readFile,rm} from 'node:fs/promises';
import {join,isAbsolute} from 'node:path';
import {tmpdir} from 'node:os';
import {randomBytes} from 'node:crypto';
import {fixture} from './http-fixtures.mjs';
const bin=process.argv[2];assert.ok(isAbsolute(bin));
const root=await mkdtemp(join(tmpdir(),'sl2440-reference-'));
const program=join(root,'program');
const source=await readFile(new URL('../core/tests/fixtures/doctor_program.rs',import.meta.url),'utf8');
const dynamic=source.replace('let mode = std::env::args().nth(1).unwrap();','let arg = std::env::args().nth(1).unwrap(); let mode = if arg == "second" { "success".to_owned() } else if arg == "dynamic" { std::fs::read_to_string("mode").unwrap().trim().to_owned() } else { arg };');
assert.notEqual(dynamic,source);await writeFile(join(root,'program.rs'),dynamic);
execFileSync(process.env.RUSTC??'rustc',['--edition=2024',join(root,'program.rs'),'-o',program]);
const token=randomBytes(32).toString('hex');let passed=false;
const base='/api/operator/v2/services/api/';
const execution=(p,key)=>({planId:p.planId,expectedRevision:p.expectedRevision,idempotencyKey:key,confirmationId:p.confirmation.id,confirmationResponse:p.confirmation.phraseKey});
const normalize=rows=>rows.map(row=>{assert.equal(new Date(row.at).toISOString(),row.at);const out={...row};delete out.at;return out;});
const observed=[];
try{
 for(const live of [false,true])for(const [name,mode,policy] of [['block','failure','block'],['warn','failure','warn'],['continue','failure','continue'],['timeout','sleep','block']]){
  const home=join(root,(live?'live-':'stopped-')+name),workspace=join(home,'workspace'),refWorkspace=join(home,'reference'),catalog=join(home,'catalog'),refCatalog=join(home,'reference-catalog');
  await mkdir(home,{recursive:true,mode:0o700});await writeFile(join(home,'UPDATE-HTTP-FIXTURE'),'generated-update-http-v1\n');execFileSync(join(bin,'examples/update-http-fixture'),[workspace]);await mkdir(refWorkspace,{mode:0o700});
  const steps=[{name:'first',command:program,args:['dynamic'],timeoutSeconds:1,failurePolicy:policy},{name:'second',command:program,args:['second'],timeoutSeconds:1,failurePolicy:'block'}];
  for(const dir of [catalog,refCatalog]){await mkdir(join(dir,'api'),{recursive:true});await writeFile(join(dir,'api/mode'),live?'success':mode);await writeFile(join(dir,'api/service.json'),JSON.stringify({id:'api',name:'Generated',description:'Generated restart comparison',executable:program,args:['sleep'],doctor:{enabled:true,steps}}));}
  const env={...process.env,HOME:home,USERPROFILE:home,SERVICE_LASSO_WORKSPACE_ROOT:refWorkspace,SERVICE_LASSO_LOCAL_ADMIN_TOKEN:token,SERVICE_LASSO_INSTANCE_REGISTRY_PATH:join(home,'instances.json'),SERVICE_LASSO_HOST_PORT_REGISTRY_PATH:join(home,'ports.json')};
  let native,reference,casePassed=false;
  try{
   native=fixture(join(bin,'lasso-gateway'),[workspace,catalog,join(bin,'lasso-process-custodian'),join(bin,'lasso-api')],{...env,PATH:'',SERVICE_LASSO_API_TOKEN:token,LASSO_OBSERVER_TOKEN:randomBytes(32).toString('hex')});
   reference=fixture(process.execPath,[new URL('./http-reference.mjs',import.meta.url).pathname,refWorkspace,refCatalog],env);
   const [nativeOrigin,refOrigin]=await Promise.all([native.ready,reference.ready]);
   async function call(origin,path,body){const response=await fetch(origin+path,{method:body===undefined?'GET':'POST',headers:{'x-service-lasso-admin-token':token,'content-type':'application/json'},...(body===undefined?{}:{body:JSON.stringify(body)}),signal:AbortSignal.timeout(20000)});const text=await response.text();assert.equal(response.status,200,path+' '+text);if(path.startsWith('/api/operator/'))assert.ok(!text.includes(token)&&!text.includes(root)&&!text.includes('PRIVATE'));const value=JSON.parse(text);return value.data??value;}
   await call(refOrigin,'/api/services/api/install',{confirm:true});
   for(const origin of [nativeOrigin,refOrigin])await call(origin,'/api/services/api/config',{confirm:true});
   async function restart(origin,key){const source=await call(origin,base+'lifecycle-availability');const plan=await call(origin,base+'preview',{actionId:'service_restart',definitionRevision:source.definitionRevision,expectedRevision:source.definitionRevision});let operation=(await call(origin,base+'execute',execution(plan,key))).operation;const end=Date.now()+20000;while(['queued','running','cancelling'].includes(operation.status)){assert.ok(Date.now()<end);await new Promise(r=>setTimeout(r,20));operation=(await call(origin,'/api/operator/v2/operations/'+operation.operationId)).operation;}return operation;}
   let prior;
   if(live){
    assert.equal((await restart(nativeOrigin,'initial-native-'+name)).status,'succeeded');
    assert.equal((await restart(refOrigin,'initial-reference-'+name)).status,'succeeded');
    prior=JSON.parse(await readFile(join(workspace,'.service-lasso/native-state/state.json'))).documents['lifecycle-v1'].owners.api;
    assert.ok(Number.isSafeInteger(prior)&&prior>0);
    for(const dir of [catalog,refCatalog])await writeFile(join(dir,'api/mode'),mode);
   }
   const nativeOperation=await restart(nativeOrigin,'native-'+name),refOperation=await restart(refOrigin,'reference-'+name);
   assert.equal(nativeOperation.status,refOperation.status);assert.equal(nativeOperation.status,policy==='block'?'failed':'succeeded');
   const nr=await call(nativeOrigin,base+'recovery?limit=25'),rr=await call(refOrigin,base+'recovery?limit=25');assert.deepEqual(normalize(nr.history.rows),normalize(rr.history.rows));
   const count=async(dir)=>(await readFile(join(dir,'api/invocations'),'utf8').catch(e=>{if(e.code==='ENOENT')return '';throw e;})).trim().split('\n').filter(Boolean).length;
   const expectedDoctor=(live?2:0)+(policy==='block'?1:2);
   assert.equal(await count(catalog),expectedDoctor);
   assert.equal(await count(refCatalog),expectedDoctor+(live?1:0)+(policy==='block'?0:1));
   const state=JSON.parse(await readFile(join(workspace,'.service-lasso/native-state/state.json'))).documents['lifecycle-v1'];
   if(live){assert.equal(state.launches.api,policy==='block'?1:2);if(policy==='block')assert.equal(state.owners.api,prior);else assert.notEqual(state.owners.api,prior);}
   const ns=await call(nativeOrigin,'/api/services'),rs=await call(refOrigin,'/api/services');assert.equal(ns.services.find(x=>x.id==='api').lifecycle.running,rs.services.find(x=>x.id==='api').lifecycle.running);
   if(live||policy!=='block')for(const origin of [nativeOrigin,refOrigin])await call(origin,'/api/services/api/stop',{confirm:true});
   observed.push((live?'live-':'stopped-')+name);casePassed=true;
  }finally{const nativeClosed=!native||await native.close();const referenceClosed=!reference||await reference.close();if(casePassed){assert.equal(nativeClosed,true);assert.equal(referenceClosed,true);}}
 }
 assert.deepEqual(observed,['stopped-block','stopped-warn','stopped-continue','stopped-timeout','live-block','live-warn','live-continue','live-timeout']);passed=true;console.log(JSON.stringify({ok:true,referenceRestartHistories:observed,generated:true}));
}finally{if(passed)await rm(root,{recursive:true,force:true});else console.error('Retained private restart reference fixture',root);}
