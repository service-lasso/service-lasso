// Real Admin HTTP confirmation and process-backed managed update; generated roots only.
import {probeUpdates} from './offline-update.mjs';
import assert from 'node:assert/strict';
import {execFileSync} from 'node:child_process';
import {mkdtemp,mkdir,readFile,writeFile,rm} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {join,isAbsolute} from 'node:path';
import {createHash,randomBytes} from 'node:crypto';
import {fixture} from './http-fixtures.mjs';
const bin=process.argv[2];
assert.ok(bin && isAbsolute(bin));
const root=await mkdtemp(join(tmpdir(),'lasso-managed-update-'));
const work=join(root,'native'),catalog=join(root,'catalog');
const hash=value=>createHash('sha256').update(value).digest('hex');
const token=()=>randomBytes(32).toString('hex');
const admin=token(),observer=token(),updates=token();
const env={PATH:'',SERVICE_LASSO_API_TOKEN:admin,LASSO_OBSERVER_TOKEN:observer,LASSO_MCP_UPDATE_TOKEN:updates};
for(const key of Object.keys(process.env))if(/^(SERVICE_LASSO_|LASSO_)/.test(key))delete process.env[key];
for(const key of ['HOME','USERPROFILE','XDG_CONFIG_HOME','XDG_STATE_HOME'])process.env[key]=root;
let owner,origin,passed=false;
const bodySecrets=[root,admin,observer,updates];
async function request(path,body,status=200,credential=admin){
  const response=await fetch(origin+path,{method:body===undefined?'GET':'POST',headers:{...(credential?{'x-service-lasso-admin-token':credential}:{}),'content-type':'application/json'},...(body===undefined?{}:{body:JSON.stringify(body)}),signal:AbortSignal.timeout(40000)});
  const text=await response.text();
  assert.equal(response.status,status,path+' '+text);
  for(const secret of bodySecrets)assert.ok(!text.includes(secret),'private response');
  return JSON.parse(text);
}
const post=(path,body,status=200,credential=admin)=>request('/api/services/pinned/'+path,body,status,credential);
try{
  await mkdir(join(catalog,'pinned'),{recursive:true});
  await writeFile(join(root,'UPDATE-HTTP-FIXTURE'),'generated-update-http-v1\n');
  execFileSync(join(bin,'examples/update-http-fixture'),[work],{stdio:'inherit'});
  const bytes=await readFile(join(bin,'lasso-process-fixture'));
  const prior=hash('managed prior archive'),next=hash('managed next archive');
  const source={type:'github-release',repo:'fixture/catalog',tag:'v1'};
  const platform={command:'tool',args:['sleep'],assetName:'fixture.zip',archiveType:'zip',sha256:prior};
  await writeFile(join(catalog,'pinned/service.json'),JSON.stringify({id:'pinned',name:'Pinned',version:'1',artifact:{kind:'archive',source,platforms:{default:platform}},updates:{mode:'install',track:'v2',candidate:{tag:'v2',sha256:next}}}));
  let nextCommand,nextReceipt,originalReceipt;
  for(const [tag,sha256] of [['v1',prior],['v2',next]]){
    const selection={service_id:'pinned',version:'1',host:{platform:process.platform,arch:process.arch},platform_key:'default',repo:source.repo,tag,asset_name:'fixture.zip',archive_type:'zip',asset_url:null,sha256,checksum_asset:null,command:'tool',args:['sleep']};
    const active=join(work,'.service-lasso/native-state/services/artifacts',hash(JSON.stringify(selection)));
    const payload=join(active,'payload'),command=join(payload,'tool');
    await mkdir(payload,{recursive:true,mode:0o700});
    await writeFile(command,bytes,{mode:0o600});
    const receipt={selection,sha256,size:bytes.length,root:payload,command,args:['sleep'],reused:false,files:{tool:hash(bytes)}};
    await writeFile(join(active,'receipt.json'),JSON.stringify(receipt));
    if(tag==='v2'){nextCommand=command;nextReceipt=join(active,'receipt.json');originalReceipt=receipt;}
  }
  const relay=join(root,'policy-relay');
  await writeFile(relay,`#!/usr/bin/python3
import os,json,pathlib,subprocess,sys,time
root=pathlib.Path(__file__).parent
with subprocess.Popen([${JSON.stringify(join(bin,'lasso-api'))},*sys.argv[1:]],stdin=subprocess.PIPE,stdout=subprocess.PIPE) as worker:
 def emit(line):
  sys.stdout.buffer.write(line);sys.stdout.buffer.flush()
 hello=json.loads(worker.stdout.readline());assert hello['pid']==worker.pid;hello['pid']=os.getpid();emit(json.dumps(hello).encode()+b'\\n')
 for line in sys.stdin.buffer:
  worker.stdin.write(line);worker.stdin.flush();answer=worker.stdout.readline();arm=root/'arm'
  if arm.exists() and json.loads(line).get('target')==arm.read_text():
   arm.unlink();(root/'held').touch();deadline=time.monotonic()+4
   while not (root/'release').exists():
    if time.monotonic()>=deadline:raise RuntimeError('release deadline')
    time.sleep(.005)
  emit(answer)
 worker.stdin.close()
`,{mode:0o700});
  owner=fixture(join(bin,'lasso-gateway'),[work,catalog,join(bin,'lasso-process-custodian'),relay],env);
  origin=await owner.ready;
  await post('install',{confirm:true});
  await post('start',{confirm:true});
  await request('/api/updates/check',{serviceId:'pinned'});
  await post('update/download',{});
  for(const [credential,status] of [[null,401],[observer,403],[updates,401]]){
    await post('update/managed/preview',{restart:true},status,credential);
  }
  await post('update/install',{confirm:true,force:true},409);
  const snapshot=async()=>JSON.parse(await readFile(join(work,'.service-lasso/native-state/state.json'),'utf8'));
  const initial=(await snapshot()).documents['lifecycle-v1'];
  for(const action of ['preview','execute']){
    const session=(await request('/api/runtime/auth/local',{method:'token',token:admin},200,null)).session.token;
    const peer=(await request('/api/runtime/auth/local',{method:'token',token:admin},200,null)).session.token;
    bodySecrets.push(session,peer);
    let body={restart:true};
    if(action==='execute'){
      const plan=await post('update/managed/preview',body,200,session);
      body={confirmationId:plan.confirmation.id,confirmationPhrase:plan.confirmation.phrase,expectedBinding:plan.confirmation.expectedBinding,idempotencyKey:token()};
      await post('update/managed/execute',body,409,peer);
    }
    await writeFile(join(root,'arm'),'/api/services/pinned/update/managed/'+action);
    const pending=post('update/managed/'+action,body,403,session);let settled=false;pending.finally(()=>{settled=true;}).catch(()=>{});
    const deadline=Date.now()+4000;
    while(!(await readFile(join(root,'held')).then(()=>true,()=>false))){assert.ok(Date.now()<deadline&&!settled);await new Promise(r=>setTimeout(r,5));}
    try{await request('/api/runtime/auth/logout',{},200,session);}finally{await writeFile(join(root,'release'),'ok');}
    await pending;await rm(join(root,'held'));await rm(join(root,'release'));
    const current=(await snapshot()).documents['lifecycle-v1'];
    assert.equal(current.owners.pinned,initial.owners.pinned);assert.equal(current.launches.pinned,initial.launches.pinned);assert.deepEqual(current.desired,initial.desired);
    await request('/api/runtime/auth/logout',{},200,peer);
  }
  const preview=await post('update/managed/preview',{restart:true});
  assert.deepEqual(preview.targets,['pinned']);
  assert.deepEqual(preview.effects,['stop_owned_target','install_verified_candidate','start_verified_target','restore_verified_prior_if_needed','restart_verified_prior_if_needed']);
  const args={confirmationId:preview.confirmation.id,confirmationPhrase:preview.confirmation.phrase,expectedBinding:preview.confirmation.expectedBinding,idempotencyKey:token()};
  for(const [credential,status] of [[null,401],[observer,403],[updates,401]]){
    await post('update/managed/execute',args,status,credential);
  }
  await post('update/managed/execute',{...args,confirmationPhrase:'wrong'},409);
  await post('update/managed/execute',{...args,force:true},400);
  // A coherent payload/receipt change keeps the claimed archive digest, but
  // must still invalidate the exact candidate confirmed by the Admin.
  await writeFile(nextCommand,'altered candidate');
  await writeFile(nextReceipt,JSON.stringify({...originalReceipt,files:{tool:hash('altered candidate')}}));
  await post('update/managed/execute',args,409);
  assert.equal((await request('/api/services/pinned/updates')).update.state,'downloadedCandidate');
  await writeFile(nextCommand,bytes);
  await writeFile(nextReceipt,JSON.stringify(originalReceipt));
  const approved=await post('update/managed/preview',{restart:true});
  const execute={confirmationId:approved.confirmation.id,confirmationPhrase:approved.confirmation.phrase,expectedBinding:approved.confirmation.expectedBinding,idempotencyKey:token()};
  const result=await post('update/managed/execute',execute);
  assert.deepEqual(result,{replayed:false,result:{serviceId:'pinned',status:'succeeded',restarted:true}});
  assert.deepEqual(await post('update/managed/execute',execute),{...result,replayed:true});
  await post('update/managed/execute',{...execute,confirmationPhrase:'different'},409);
  assert.equal((await request('/api/services/pinned/updates')).update.state,'installed');
  assert.equal(await owner.close(),true);owner=null;
  owner=fixture(join(bin,'lasso-gateway'),[work,catalog,join(bin,'lasso-process-custodian'),join(bin,'lasso-api')],env);
  origin=await owner.ready;
  assert.deepEqual(await post('update/managed/execute',execute),{...result,replayed:true});
  assert.equal(await owner.close(),true);owner=null;
  const rotated=token();bodySecrets.push(rotated);env.SERVICE_LASSO_API_TOKEN=rotated;
  owner=fixture(join(bin,'lasso-gateway'),[work,catalog,join(bin,'lasso-process-custodian'),join(bin,'lasso-api')],env);
  origin=await owner.ready;
  await post('update/managed/execute',execute,401,admin);
  await post('update/managed/execute',execute,409,rotated);
  assert.equal((await request('/api/services/pinned/updates',undefined,200,rotated)).update.state,'installed');
  await post('stop',{confirm:true},200,rotated);
  assert.equal(await owner.close(),true);owner=null;
  await probeUpdates(bin,work);
  passed=true;
}finally{
  if(owner)assert.equal(await owner.close(),true,'managed listener shutdown');
  if(passed)await rm(root,{recursive:true,force:true});
  else console.error('Retained generated managed-update evidence at '+root);
}
console.log('PASS actual Admin managed preview/execute/replay/reopen, denied roles, ordinary live force refusal, changed receipt and confirmation denial; generated local native processes only');
