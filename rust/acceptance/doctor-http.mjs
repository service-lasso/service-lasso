// Generated local doctor execution. Default proof requires actual fleet/client reads.
import assert from 'node:assert/strict';
import {execFileSync,spawnSync} from 'node:child_process';
import {mkdtemp,mkdir,writeFile,readFile,rm,appendFile} from 'node:fs/promises';
import {readFileSync} from 'node:fs';
import {join,isAbsolute} from 'node:path';
import {tmpdir} from 'node:os';
import {randomBytes,createHash} from 'node:crypto';
import {fileURLToPath} from 'node:url';
import {createServer,createConnection} from 'node:net';
import {fixture} from './http-fixtures.mjs';
const bin=process.argv[2],nativeOnly=process.argv[3]==='--native-only';
assert.ok(bin&&isAbsolute(bin));
if(!nativeOnly)assert.ok(process.env.FLEET_RUST_CLIENT_PROBE,'actual typed recovery reader required');
if(!nativeOnly)assert.ok(process.env.DOCTOR_RUST_CLIENT_PROBE,'actual consuming doctor Client required');
const root=await mkdtemp(join(tmpdir(),'lasso-doctor-http-'));
const token=()=>randomBytes(32).toString('hex');
const admin=token(),observer=token(),lifecycle=token(),secrets=new Set([admin,observer,lifecycle]);
for(const key of Object.keys(process.env))if(/^(SERVICE_LASSO_|LASSO_)/.test(key))delete process.env[key];
const program=join(root,'doctor-program'+(process.platform==='win32'?'.exe':''));
const source=fileURLToPath(new URL('../core/tests/fixtures/doctor_program.rs',import.meta.url));
execFileSync(process.env.RUSTC??'rustc',['--edition=2024',source,'-o',program],{stdio:'inherit'});
const programBytes=await readFile(program),witnessed=[];
let passed=false;const cases=[],nativeOrigins=new Set();
const delay=ms=>new Promise(resolve=>setTimeout(resolve,ms));
const tcp=address=>new Promise(resolve=>{const connection=createConnection(address);connection.once('connect',()=>{connection.destroy();resolve(true);});connection.once('error',()=>resolve(false));connection.setTimeout(500,()=>{connection.destroy();resolve(false);});});
const port=async()=>{const server=createServer();await new Promise(resolve=>server.listen(0,'127.0.0.1',resolve));const result=server.address().port;await new Promise(resolve=>server.close(resolve));return result;};
async function request(origin,path,body,status=200,credential=admin){
  const response=await fetch(origin+path,{method:body===undefined?'GET':'POST',headers:{'content-type':'application/json',...(credential?(path==='/api/mcp'?{authorization:'Bearer '+credential}:{'x-service-lasso-admin-token':credential}):{})},...(body===undefined?{}:{body:JSON.stringify(body)}),signal:AbortSignal.timeout(40000)});
  const text=await response.text();assert.equal(response.status,status,path+' response status');
  if(!path.startsWith('/api/runtime/auth/local'))for(const value of [root,'PRIVATE',...secrets])assert.ok(!text.includes(value),'private doctor material in response');
  const result=JSON.parse(text);
  if(status===200&&path.startsWith('/api/operator/v2/')){if(nativeOrigins.has(origin))assert.equal(response.headers.get('cache-control'),'no-store');assert.deepEqual(Object.keys(result).sort(),['contractVersion','data','generatedAt','requestId']);assert.equal(result.contractVersion,'service-lasso-operator.v2');assert.equal(new Date(result.generatedAt).toISOString(),result.generatedAt);return result.data;}
  return result;
}
const step=(mode,policy='block',extra={})=>({name:mode,command:program,args:[mode],failurePolicy:policy,timeoutSeconds:2,...extra});
async function makeCase(name,steps,reference=true,otherPlain=false){
  const home=join(root,name);await mkdir(home,{mode:0o700});
  const workspace=join(home,'workspace'),catalog=join(home,'catalog');
  await writeFile(join(home,'UPDATE-HTTP-FIXTURE'),'generated-update-http-v1\n');
  execFileSync(join(bin,'examples/update-http-fixture'),[workspace],{stdio:'inherit'});
  const referenceWorkspace=join(home,'reference-workspace'),referenceCatalog=join(home,'reference-catalog');
  await mkdir(referenceWorkspace,{mode:0o700});
  for(const folder of [catalog,referenceCatalog])for(const id of ['api','other']){await mkdir(join(folder,id),{recursive:true});await writeFile(join(folder,id,'service.json'),JSON.stringify({id,name:id,description:'Generated native doctor acceptance',executable:program,args:otherPlain&&id==='other'?['controlled']:['success'],...(otherPlain&&id==='other'?{restartPolicy:{enabled:true,onCrash:true,maxAttempts:1,backoffSeconds:0}}:{doctor:{enabled:true,steps}})}));}
  const env={...process.env,HOME:home,USERPROFILE:home,XDG_CONFIG_HOME:home,XDG_STATE_HOME:home,SERVICE_LASSO_INSTANCE_REGISTRY_PATH:join(home,'instances.json'),SERVICE_LASSO_HOST_PORT_REGISTRY_PATH:join(home,'ports.json')};
  const c={home,workspace,catalog,referenceCatalog,owner:null,refOwner:null,origin:null,refOrigin:null,credential:admin,events:[],
    async open(credential=admin){this.credential=credential;this.owner=fixture(join(bin,'lasso-gateway'),[workspace,catalog,join(bin,'lasso-process-custodian'),join(bin,'lasso-api')],{...env,PATH:'',SERVICE_LASSO_API_TOKEN:credential,LASSO_OBSERVER_TOKEN:observer,LASSO_MCP_LIFECYCLE_TOKEN:lifecycle},{onEvent:event=>{if(event.event==='recovered'){event.state=JSON.parse(readFileSync(join(workspace,'.service-lasso/native-state/state.json'),'utf8'));if(this.observationAddress){const probe=spawnSync(process.execPath,['-e',`const s=require('node:net').connect(${this.observationAddress.port},'127.0.0.1');s.on('connect',()=>process.exit(0));s.on('error',()=>process.exit(1));s.setTimeout(500,()=>process.exit(1));`],{timeout:2000});event.descendantReachable=probe.status===0;}}this.events.push(event);}});this.origin=await this.owner.ready;nativeOrigins.add(this.origin);},
    async close(){if(this.owner){assert.equal(await this.owner.close(),true,'doctor gateway owned shutdown');this.owner=null;}if(this.refOwner){assert.equal(await this.refOwner.close(),true,'reference owned shutdown');this.refOwner=null;}},
    async count(ref=false,id='api'){return (await readFile(join(ref?referenceCatalog:catalog,id,'invocations'),'utf8').catch(error=>{if(error.code==='ENOENT')return '';throw error;})).trim().split('\n').filter(Boolean).length;},
    async snapshot(){const bytes=await readFile(join(workspace,'.service-lasso/native-state/state.json'));assert.ok(bytes.length<=262144);return JSON.parse(bytes);},
  };
  cases.push(c);await c.open();
  if(reference){c.refOwner=fixture(process.execPath,[fileURLToPath(new URL('./http-reference.mjs',import.meta.url)),referenceWorkspace,referenceCatalog],env);c.refOrigin=await c.refOwner.ready;}
  return c;
}
const base=id=>'/api/operator/v2/services/'+id+'/';
async function sourceFor(c,ref=false,id='api',credential=c.credential){
  if(!ref&&nativeOnly)return (await request(c.origin,base(id)+'lifecycle-availability',undefined,200,credential)).definitionRevision;
  const value=await request(ref?c.refOrigin:c.origin,base(id)+'recovery?limit=25',undefined,200,ref?null:credential);
  assert.equal(value.doctor.id,'service_recovery_doctor');assert.equal(value.doctor.availability.available,true);assert.equal(value.doctor.expectedRevision,value.definitionRevision);return value.definitionRevision;
}
async function preview(c,ref=false,id='api',credential=c.credential){const definition=await sourceFor(c,ref,id,credential);return request(ref?c.refOrigin:c.origin,base(id)+'preview',{actionId:'service_recovery_doctor',definitionRevision:definition,expectedRevision:definition},200,ref?null:credential);}
function execution(plan,key=token()){return {planId:plan.planId,expectedRevision:plan.expectedRevision,idempotencyKey:key,confirmationId:plan.confirmation.id,confirmationResponse:plan.confirmation.phraseKey};}
function normalizedPlan(plan){const copy=structuredClone(plan);for(const key of ['planId','definitionRevision','expectedRevision','generation','modelEpoch']){assert.equal(typeof copy[key],'string');assert.ok(copy[key].length);delete copy[key];}for(const value of [copy.expiresAt,copy.confirmation.expiresAt])assert.equal(new Date(value).toISOString(),value);assert.equal(copy.confirmation.required,true);assert.ok(copy.confirmation.id&&copy.confirmation.phraseKey);delete copy.expiresAt;copy.confirmation={required:true};return copy;}
async function settle(c,operation,ref=false,credential=c.credential){const until=Date.now()+20000;while(['queued','running','cancelling'].includes(operation.status)){assert.ok(Date.now()<until,'doctor terminal deadline');await delay(30);operation=(await request(ref?c.refOrigin:c.origin,'/api/operator/v2/operations/'+operation.operationId,undefined,200,ref?null:credential)).operation;}assert.equal(operation.cancellationSupported,false);assert.equal(operation.outcome,operation.status);return operation;}
function normalizeRows(rows){return rows.map(row=>{assert.equal(new Date(row.at).toISOString(),row.at);const copy={...row};delete copy.at;return copy;});}
async function actualReader(c,expectedRows){
  if(nativeOnly)return;
  const path=process.env.FLEET_RUST_CLIENT_PROBE,pin=process.env.FLEET_RUST_CLIENT_SHA256;assert.ok(isAbsolute(path)&&/^[a-f0-9]{64}$/.test(pin??''));assert.equal(createHash('sha256').update(await readFile(path)).digest('hex'),pin);
  const result=spawnSync(path,['fleet'],{env:{...process.env,FLEET_TEST_ORIGIN:c.origin,FLEET_TEST_ADMIN_TOKEN:c.credential},timeout:30000,maxBuffer:16384});assert.equal(result.status,0,'actual typed recovery client');const value=JSON.parse(String(result.stdout));assert.equal(value.doctorAvailable,true);assert.equal(value.historyRows,expectedRows);assert.equal(value.recoveryService,'api');witnessed.push('actual typed recovery grant and committed doctor rows');
}
try{
  for(const policy of ['block','warn','continue']){
    const c=await makeCase(policy,[step('failure',policy),step('success')]);const plan=await preview(c),referencePlan=await preview(c,true);
    assert.deepEqual(normalizedPlan(plan),normalizedPlan(referencePlan));assert.deepEqual(plan.effects,['run_recovery_doctor']);
    const before=(await c.snapshot()).generation;
    await request(c.origin,base('api')+'preview?bad=true',{actionId:'service_recovery_doctor',definitionRevision:plan.definitionRevision,expectedRevision:plan.expectedRevision},400);
    await request(c.origin,base('api')+'preview',{actionId:'service_recovery_doctor',definitionRevision:plan.definitionRevision,expectedRevision:plan.expectedRevision,input:{}},400);
    await request(c.origin,base('api')+'preview',{actionId:'service_recovery_doctor',definitionRevision:plan.definitionRevision,expectedRevision:plan.expectedRevision},403,observer);
    await request(c.origin,base('api')+'preview',{actionId:'service_recovery_doctor',definitionRevision:plan.definitionRevision,expectedRevision:plan.expectedRevision},401,null);
    const body=execution(plan);await request(c.origin,base('api')+'execute',{...body,confirmationResponse:'wrong'},409);assert.equal((await c.snapshot()).generation,before);assert.equal(await c.count(),0);
    const submitted=await request(c.origin,base('api')+'execute',body);assert.equal(submitted.operation.cancellationSupported,false);
    const native=await settle(c,submitted.operation),ref=await settle(c,(await request(c.refOrigin,base('api')+'execute',execution(referencePlan),200,null)).operation,true);
    assert.equal(native.status,policy==='block'?'failed':'succeeded');assert.equal(native.status,ref.status);assert.equal(await c.count(),policy==='block'?1:2);assert.equal(await c.count(true),await c.count());
    assert.deepEqual((await request(c.origin,base('api')+'execute',body)).operation,native);assert.equal(await c.count(),policy==='block'?1:2);
    if(!nativeOnly){const history=(await request(c.origin,base('api')+'recovery?limit=25')).history.rows,expected=(await request(c.refOrigin,base('api')+'recovery?limit=25',undefined,200,null)).history.rows;assert.deepEqual(normalizeRows(history),normalizeRows(expected));await actualReader(c,1);}
    const other=await preview(c,false,'other');await request(c.origin,base('other')+'execute',execution(other,body.idempotencyKey),409);assert.equal(await c.count(false,'other'),0);
    assert.equal(await c.owner.close(),true);c.owner=null;await c.open();assert.deepEqual((await request(c.origin,base('api')+'execute',body)).operation,native);assert.equal(await c.count(),policy==='block'?1:2);
    const replacement=token();secrets.add(replacement);assert.equal(await c.owner.close(),true);c.owner=null;await c.open(replacement);await request(c.origin,'/api/operator/v2/operations/'+native.operationId,undefined,404,replacement);await request(c.origin,base('api')+'execute',body,409,replacement);await request(c.origin,base('api')+'execute',body,401,admin);
    await c.close();witnessed.push('reference '+policy+' outcome, counters, private refusal, scoped replay and reopen');
  }
  if(!nativeOnly){
    const c=await makeCase('typed-client-success',[step('success')],false);
    const client=process.env.DOCTOR_RUST_CLIENT_PROBE,pin=process.env.DOCTOR_RUST_CLIENT_SHA256;
    assert.ok(isAbsolute(client)&&/^[a-f0-9]{64}$/.test(pin??''));assert.equal(createHash('sha256').update(await readFile(client)).digest('hex'),pin);assert.equal(await c.count(),0);
    const result=spawnSync(client,['doctor-execute','api'],{env:{PATH:'',...Object.fromEntries(['SystemRoot','WINDIR','TEMP','TMP'].filter(k=>process.env[k]).map(k=>[k,process.env[k]])),FLEET_TEST_ORIGIN:c.origin,FLEET_TEST_ADMIN_TOKEN:c.credential},timeout:40000,maxBuffer:16384});
    assert.equal(result.status,0,'actual consuming Doctor Client');for(const secret of [root,...secrets])assert.ok(!String(result.stdout).includes(secret)&&!String(result.stderr).includes(secret));
    const proof=JSON.parse(String(result.stdout));assert.equal(proof.doctor,true);assert.equal(proof.serviceId,'api');assert.equal(proof.sameRootRead,true);assert.equal(proof.receipt.status,'succeeded');assert.equal(proof.receipt.phase,'completed');assert.equal(proof.receipt.sourceObservationFailed,false);assert.equal(proof.historyCorrelatedToOperation,false);assert.equal(proof.effectsIndependentlyVerified,false);assert.equal(proof.defaultCancellationAvailable,false);
    assert.equal(proof.historyRowsBefore,0);assert.equal(proof.historyRowsAfter,1);assert.equal(await c.count(),1);
    const record=Object.values((await c.snapshot()).documents['doctor-runs-v1']).find(r=>r.claim?.operationId===proof.receipt.operationId);assert.ok(record);assert.equal(record.status,'succeeded');assert.equal(record.completedSteps,1);assert.equal(record.failedSteps,0);
    assert.equal((await request(c.origin,'/api/operator/v2/operations/'+proof.receipt.operationId)).operation.operationId,proof.receipt.operationId);
    await c.close();witnessed.push('actual signed Rust Client consumes Doctor preview/execute and same-root receipt; controller counts one generated program, history remains uncorrelated');
  }
  const timeout=await makeCase('timeout',[step('sleep','block',{timeoutSeconds:1})]);const timedPlan=await preview(timeout),refTimedPlan=await preview(timeout,true);assert.deepEqual(normalizedPlan(timedPlan),normalizedPlan(refTimedPlan));
  const timed=await settle(timeout,(await request(timeout.origin,base('api')+'execute',execution(timedPlan))).operation),refTimed=await settle(timeout,(await request(timeout.refOrigin,base('api')+'execute',execution(refTimedPlan),200,null)).operation,true);assert.equal(timed.status,'failed');assert.equal(timed.status,refTimed.status);assert.equal(await timeout.count(),1);assert.equal(await timeout.count(true),1);
  if(!nativeOnly){assert.deepEqual(normalizeRows((await request(timeout.origin,base('api')+'recovery?limit=25')).history.rows),normalizeRows((await request(timeout.refOrigin,base('api')+'recovery?limit=25',undefined,200,null)).history.rows));await actualReader(timeout,1);}await timeout.close();witnessed.push('actual native and reference timeout fail without successful continuation');
  const drift=await makeCase('drift',[step('success')],false);const driftPlan=await preview(drift),driftBody=execution(driftPlan);await appendFile(program,'changed');await request(drift.origin,base('api')+'execute',driftBody,409);assert.equal(await drift.count(),0);await writeFile(program,programBytes);await drift.close();witnessed.push('changed native program refused before process launch');
  if(process.platform==='linux'){
    const c=await makeCase('doctor-retry-serialization',[step('sleep','block',{timeoutSeconds:3})],false,true);
    await request(c.origin,'/api/services/other/start',{confirm:true});
    const run=join(c.workspace,'.service-lasso/native-state/services/run/other');
    const {readdir}=await import('node:fs/promises');
    const dirs=(await readdir(run,{withFileTypes:true})).filter(entry=>entry.isDirectory());assert.equal(dirs.length,1);const cwd=join(run,dirs[0].name);
    const plan=await preview(c);let op=(await request(c.origin,base('api')+'execute',execution(plan))).operation;
    const deadline=Date.now()+12000;while(await c.count()===0){assert.ok(Date.now()<deadline);await delay(10);}
    await writeFile(join(cwd,'crash'),'fixture crash');await delay(700);
    assert.equal((await c.snapshot()).documents['lifecycle-v1'].launches.other,1,'retry held during doctor');
    await rm(join(cwd,'crash'));op=await settle(c,op);assert.equal(op.status,'failed');
    while((await c.snapshot()).documents['lifecycle-v1'].launches.other!==2){assert.ok(Date.now()<deadline,'retry resumes after doctor');await delay(30);}
    await c.close();witnessed.push('actual crashed service retry waits for timed doctor and resumes after settlement');
  }
  if(process.platform==='linux'){
    const address={host:'127.0.0.1',port:await port()};
    const c=await makeCase('doctor-engine-loss',[step('tree','block',{timeoutSeconds:15,env:{DOCTOR_TEST_ADDRESS:address.host+':'+address.port}})],false);c.observationAddress=address;
    const plan=await preview(c),op=(await request(c.origin,base('api')+'execute',execution(plan))).operation;
    const deadline=Date.now()+12000;while(!(await tcp(address))){assert.ok(Date.now()<deadline);await delay(10);}
    const worker=c.events.find(event=>event.event==='ready');assert.ok(Number.isInteger(worker?.pid)&&worker.pid>1);
    process.kill(worker.pid,'SIGKILL');
    while(!c.events.some(event=>event.event==='recovered')){assert.ok(Date.now()<deadline);await delay(10);}
    const recovered=c.events.find(event=>event.event==='recovered');
    const record=Object.values(recovered.state.documents['doctor-runs-v1']).find(record=>record.claim?.operationId===op.operationId);
    assert.equal(record?.status,'cancelled','durable settlement precedes replacement');assert.equal(recovered.descendantReachable,false,'descendant gone when replacement observed');assert.equal(await tcp(address),false);
    assert.equal((await settle(c,op)).status,'cancelled');await c.close();witnessed.push('policy worker loss settles doctor and descendant before replacement');
  }
  for(const revoke of [false,true]){
    const address={host:'127.0.0.1',port:await port()};const c=await makeCase(revoke?'revoked-session':'native-cancel',[step('tree','block',{timeoutSeconds:15,env:{DOCTOR_TEST_ADDRESS:address.host+':'+address.port}}),step('success')],false,true);
    let credential=admin,otherCredential=observer;
    if(revoke){credential=(await request(c.origin,'/api/runtime/auth/local',{method:'token',token:admin},200,null)).session.token;otherCredential=(await request(c.origin,'/api/runtime/auth/local',{method:'token',token:admin},200,null)).session.token;secrets.add(credential);secrets.add(otherCredential);}
    const plan=await preview(c,false,'api',credential),body=execution(plan);if(revoke)await request(c.origin,base('api')+'execute',body,409,otherCredential);
    const operation=(await request(c.origin,base('api')+'execute',body,200,credential)).operation;assert.equal(operation.cancellationSupported,false);const deadline=Date.now()+5000;while(!(await tcp(address))){assert.ok(Date.now()<deadline);await delay(10);}
    assert.equal((await request(c.origin,'/api/services/other/start',{confirm:true},409,admin)).error,'doctor_busy');assert.equal((await c.snapshot()).documents['lifecycle-v1'].launches.other,undefined);await request(c.origin,'/api/health',undefined,200,admin);
    await request(c.origin,'/api/services/other/start',{confirm:true},401,null);await request(c.origin,'/api/services/other/start',{confirm:true},403,observer);
    const rpc=await request(c.origin,'/api/mcp',{jsonrpc:'2.0',id:'doctor-busy-proof',method:'tools/call',params:{name:'service_lasso_start_service',arguments:{serviceId:'other',execute:true}}},200,lifecycle);assert.equal(rpc.error?.code,-32000);assert.ok(!Object.hasOwn(rpc,'result'));
    await request(c.origin,'/api/operator/v2/operations/'+operation.operationId,undefined,revoke?404:403,otherCredential);
    if(revoke){await request(c.origin,'/api/runtime/auth/logout',{},200,credential);await request(c.origin,'/api/operator/v2/operations/'+operation.operationId,undefined,401,credential);let record;do{assert.ok(Date.now()<deadline);await delay(30);record=Object.values((await c.snapshot()).documents['doctor-runs-v1']).find(record=>record.claim?.operationId===operation.operationId);}while(record?.status!=='cancelled');}
    else{assert.equal((await request(c.origin,'/api/operator/v2/operations/'+operation.operationId+'/cancel',{},200,credential)).status,'cancelling');assert.equal((await settle(c,operation,false,credential)).status,'cancelled');}
    assert.equal(await c.count(),1);assert.equal(await tcp(address),false);await c.close();witnessed.push(revoke?'session revocation settles owned cancellation before shutdown':'standalone native cancellation tears down actual descendant; no public cancel negotiation claimed');
  }
  passed=true;
}finally{for(const c of cases)await c.close();if(passed)await rm(root,{recursive:true,force:true});else console.error('Retained generated doctor evidence at '+root);}
console.log(JSON.stringify({ok:true,scope:nativeOnly?'native-doctor-http-and-reference':'native-doctor-http-reference-and-typed-client',witnessed,limits:['generated local native programs','default public doctor cancellation flag false; Rust negotiation unadopted','implicit restart doctor and remaining backend qualification stay open']}));
