// SPEC-2270 C1-C4: strict, opt-in editor profile; never a live source directory.
import assert from 'node:assert/strict';
import {spawnSync} from 'node:child_process';
import {createHash,randomBytes} from 'node:crypto';
import {mkdir,mkdtemp,readFile,rm,writeFile} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {join,isAbsolute} from 'node:path';
import {fixture} from './http-fixtures.mjs';
const bin=process.argv[2];assert.ok(bin&&isAbsolute(bin),'ABSOLUTE_BIN_DIR required');
const root=await mkdtemp(join(tmpdir(),'lasso-config-'));
let removed=false,reported=false,cleanupAttempted=false;
function retain(){if(!reported){reported=true;console.error('Retained configuration fixture pending successful teardown: '+root);}}
const onExit=()=>{if(!removed)retain();};
process.once('exit',onExit);
const admin=randomBytes(32).toString('hex'),observer=randomBytes(32).toString('hex');
const owners=[],passed=[],failures=[];let clean=true,complete=false,native;
const digest=text=>createHash('sha256').update(text).digest('hex');
async function failure(name,error){
 failures.push(name);
 try{await writeFile(join(root,name+'.failure.private.log'),String(error?.stack??error),{mode:0o600,flag:'wx'});}
 catch{failures.push('failure-evidence-unavailable');}
}
const check=async(name,fn)=>{try{await fn();passed.push(name);}catch(error){await failure(name,error);}};
async function launch(command,args,env){const owner=fixture(command,args,env);owners.push(owner);return owner.ready;}
async function call(api,path,token=admin,method='GET',body,key){
 const response=await fetch(api+path,{method,headers:{...(token?{authorization:'Bearer '+token}:{}),...(body?{'content-type':'application/json'}:{}),...(key?{'idempotency-key':key}:{})},body:body&&JSON.stringify(body),signal:AbortSignal.timeout(10000)});
 const text=await response.text();for(const value of [admin,observer,'fixture-private-credential','untrusted-actor','private-reason',...(api===native?[root]:[])])assert.ok(!text.includes(value),'response privacy');
 return {status:response.status,body:JSON.parse(text)};
}
try{
 const source=join(root,'source'),catalog=join(root,'catalog'),workspace=join(root,'work'),referenceWork=join(root,'reference');
 for(const name of ['source','work','reference','home','foreign'])await mkdir(join(root,name),{mode:0o700});
 await mkdir(join(source,'demo'));
 const manifest={id:'demo',name:'Before',description:'Configuration fixture',executable:join(bin,'lasso-process-fixture'),args:['sleep']};
 await writeFile(join(source,'demo/service.json'),JSON.stringify(manifest,null,2));
 const env={...Object.fromEntries(['SystemRoot','WINDIR'].filter(k=>process.env[k]).map(k=>[k,process.env[k]])),PATH:'',HOME:join(root,'home'),USERPROFILE:join(root,'home')};
 const gateway=join(bin,'lasso-gateway'),args=[workspace,catalog,join(bin,'lasso-process-custodian'),join(bin,'lasso-api')];
 const identity={...env,SERVICE_LASSO_API_TOKEN:admin,LASSO_OBSERVER_TOKEN:observer};
 const prepared=spawnSync(gateway,['--prepare-editor',source,catalog,workspace],{env,encoding:'utf8',timeout:10000});
 assert.equal(prepared.status,0);assert.deepEqual(JSON.parse(prepared.stdout),{prepared:true});
 await check('default-refuses-writable-catalog',async()=>{const r=spawnSync(gateway,args,{env:identity,encoding:'utf8',timeout:10000});assert.equal(r.status,1);assert.match(r.stderr,/writable catalog requires explicit admission/);});
 await check('foreign-owner-cannot-adopt-catalog',async()=>{const r=spawnSync(gateway,[join(root,'foreign'),...args.slice(1)],{env:{...identity,LASSO_WRITABLE_CATALOG:'1'},encoding:'utf8',timeout:10000});assert.equal(r.status,1);assert.match(r.stderr,/unbound catalog/);});
 native=await launch(gateway,args,{...identity,LASSO_WRITABLE_CATALOG:'1'});
 const reference=await launch(process.execPath,[join(import.meta.dirname,'http-reference.mjs'),referenceWork,source],{...env,SERVICE_LASSO_WORKSPACE_ROOT:referenceWork,SERVICE_LASSO_LOCAL_ADMIN_TOKEN:admin});
 const path='/api/services/d%65mo/config?view=editor';let original,submitted;
 await check('read-contract-and-byte-hash',async()=>{
  const [a,b]=await Promise.all([call(native,path),call(reference,path)]);assert.equal(a.status,200);assert.equal(b.status,200);
  original=a.body;for(const field of ['serviceId','fileName','content','hash','backupCount','revisions','safety'])assert.deepEqual(a.body[field],b.body[field]);
  assert.equal(a.body.hash,digest(a.body.content));assert.equal(a.body.path,'service.json');
 });
 await check('read-and-write-permissions',async()=>{
  assert.equal((await call(native,path,null)).status,401);assert.equal((await call(native,path,observer)).status,403);
  assert.equal((await call(native,path,observer,'PUT',{content:'{}'},'observer')).status,403);
 });
 await check('required-cas-and-key',async()=>{
  assert.equal((await call(native,path,admin,'PUT',{content:'{}'})).status,428);
  assert.equal((await call(native,path,admin,'PUT',{content:'{}'},'missing-cas')).status,409);
 });
 await check('actual-normalized-save-and-durable-backup',async()=>{
  const content=JSON.stringify({...manifest,name:'After'},null,2);
  submitted={content,actor:'native-owner',reason:null,expectedRevision:original.revision,expectedHash:original.hash};
  const [a,b]=await Promise.all([call(native,path,admin,'PUT',submitted,'save-once'),call(reference,path,admin,'PUT',submitted)]);
  assert.equal(a.status,200);assert.equal(b.status,200);
  for(const field of ['serviceId','fileName','hash','validationStatus'])assert.deepEqual(a.body[field],b.body[field]);
  for(const field of ['actor','reason','previousHash','currentHash','validationStatus','content'])assert.deepEqual(a.body.backup[field],b.body.backup[field]);
  assert.equal(await readFile(join(catalog,'demo/service.json'),'utf8'),await readFile(join(source,'demo/service.json'),'utf8'));
  const replay=await call(native,path,admin,'PUT',submitted,'save-once');assert.deepEqual(replay.body,a.body);
  assert.equal((await call(native,path)).body.backupCount,1);
 });
 await check('revision-hash-identity-and-secret-refusals',async()=>{
  const current=(await call(native,path)).body;
  const body={content:JSON.stringify({...manifest,name:'Latest'}),expectedRevision:current.revision,expectedHash:current.hash};
  assert.equal((await call(native,path,admin,'PUT',{...body,expectedRevision:0},'stale')).status,409);
  assert.equal((await call(native,path,admin,'PUT',{...body,expectedHash:original.hash},'hash')).status,409);
  assert.equal((await call(native,path,admin,'PUT',{...body,content:JSON.stringify({...manifest,id:'other'})},'identity')).status,400);
  assert.equal((await call(native,path,admin,'PUT',{...body,content:JSON.stringify({...manifest,env:{PASSWORD:'fixture-private-credential'}})},'secret')).status,400);
  assert.equal((await call(native,path,admin,'PUT',{...body,content:JSON.stringify({...manifest,executable:'untrusted'})},'command')).status,400);
  assert.equal((await call(native,path,admin,'PUT',{...body,content:'{"id":"demo","id":"other"}'},'duplicate')).status,400);
  assert.equal((await call(native,path)).body.backupCount,1);
 });
 await check('same-cas-race-admits-one-write',async()=>{
  const current=(await call(native,path)).body;
  const body={content:JSON.stringify({...manifest,name:'Raced'}),expectedRevision:current.revision,expectedHash:current.hash,actor:'untrusted-actor',reason:'private-reason'};
  const results=await Promise.all([call(native,path,admin,'PUT',body,'race-a'),call(native,path,admin,'PUT',body,'race-b')]);assert.deepEqual(results.map(r=>r.status).sort(),[200,409]);
  assert.equal((await call(native,path)).body.backupCount,2);
 });
 await check('restart-replays-original-receipt-without-writing',async()=>{
  const owner=owners[0];assert.equal(await owner.close(),true);owners.splice(0,1);
  native=await launch(gateway,args,{...identity,LASSO_WRITABLE_CATALOG:'1'});
  const before=(await call(native,path)).body;
  const result=await call(native,path,admin,'PUT',submitted,'save-once');assert.equal(result.status,200);assert.equal(result.body.hash,digest(JSON.stringify({...manifest,name:'After'},null,2)+'\n'));
  const after=(await call(native,path)).body;assert.equal(after.hash,before.hash);assert.equal(after.backupCount,before.backupCount);assert.equal(JSON.parse(after.content).name,'Raced');
 });
 complete=failures.length===0;
}catch(error){await failure('fixture-startup-or-execution',error);}
finally{
 // Announce custody before any fallible owned shutdown, including a hung close.
 retain();
 for(const owner of owners.reverse()){
  try{if(!await owner.close()){clean=false;failures.push('unconfirmed-shutdown');}}
  catch(error){clean=false;await failure('fixture-shutdown-failed',error);}
 }
 if(complete&&clean){
  cleanupAttempted=true;
  try{await rm(root,{recursive:true,force:true});removed=true;process.removeListener('exit',onExit);console.error('Configuration fixture removed after confirmed shutdown: '+root);}
  catch(error){await failure('fixture-cleanup-failed',error);}
 }
}
console.log(JSON.stringify({suite:'configuration-editor',ok:failures.length===0,qualified:false,fixtureDisposition:removed?'removed':cleanupAttempted?'cleanup-unconfirmed':'retained',passed,failures,outsideNativeProof:['legacy-unconditional-save-clients','general-launch-and-broker-declaration-editing','live-catalog-adoption']}));
process.exitCode=Number(failures.length!==0);
