// Compare complete HTTP bodies from two real isolated listeners.
import assert from 'node:assert/strict';
import {execFileSync} from 'node:child_process';
import {fixture} from './http-fixtures.mjs';
import {randomBytes,createHash} from 'node:crypto';
import {mkdir,mkdtemp,writeFile,rm} from 'node:fs/promises';
import {join,isAbsolute} from 'node:path';
import {tmpdir} from 'node:os';
import {fileURLToPath} from 'node:url';

const bin=process.argv[2];
assert.ok(bin && isAbsolute(bin));
const oldBin=process.argv[3];
if(oldBin)assert.ok(isAbsolute(oldBin));
const root=await mkdtemp(join(tmpdir(),'lasso-update-http-'));
const catalog=join(root,'catalog');
let work=join(root,'native');
const token=()=>randomBytes(32).toString('hex');
const admin=token(),observer=token(),sentinel=token();
for(const key of Object.keys(process.env))
  if(/^(SERVICE_LASSO_|LASSO_)/.test(key))delete process.env[key];
for(const key of ['HOME','USERPROFILE','XDG_CONFIG_HOME','XDG_STATE_HOME'])process.env[key]=root;
process.env.SERVICE_LASSO_INSTANCE_REGISTRY_PATH=join(root,'instances.json');
process.env.SERVICE_LASSO_HOST_PORT_REGISTRY_PATH=join(root,'ports.json');
const owners=[];
async function launch(command,args,env){
  const owner=fixture(command,args,env);
  owners.push(owner);
  return owner.ready;
}
const passed=[];
let proofReady=false;
try{
  await mkdir(work,{mode:0o700});
  for(const [id,deps] of Object.entries({'@db':[],api:['@db'],cache:['@db'],frontend:['cache','api'],leaf:['frontend'],solo:[],java:[],consumer:['api']})){
    await mkdir(join(catalog,id),{recursive:true});
    await writeFile(join(catalog,id,'service.json'),JSON.stringify({
      id,name:id+' service',description:'Generated',depend_on:deps,executable:join(bin,'lasso-process-fixture'),
      ...(id==='java'?{role:'provider',provides:{java:'17.0.18'},serviceorder:5}:{}),
      ...(id==='api'?{serviceorder:10}:{}),
      ...(id==='consumer'?{requires:{java:'>=17'}}:{}),
      args:['sleep'],env:{PRIVATE_VALUE:sentinel}
    }));
  }
  const reference=await launch(process.execPath,[fileURLToPath(new URL('./http-reference.mjs',import.meta.url)),
    join(root,'reference'),catalog],process.env);
  let api=await launch(join(bin,'lasso-gateway'),[work,catalog,join(bin,'lasso-process-custodian'),join(bin,'lasso-api')],
    {PATH:'',SERVICE_LASSO_API_TOKEN:admin,LASSO_OBSERVER_TOKEN:observer});
  async function read(origin,path,status,credential){
    const r=await fetch(origin+path,{redirect:'error',signal:AbortSignal.timeout(5000),
      headers:credential?{'x-service-lasso-admin-token':credential}:{}});
    assert.equal(r.status,status,path);
    const text=await r.text();
    for(const secret of [root,admin,observer,sentinel])assert.ok(!text.includes(secret));
    return JSON.parse(text);
  }
  function normalized(value){
    for(const row of value.services??[value]){
      const time=row.update.updatedAt;
      assert.equal(new Date(time).toISOString(),time);
      assert.ok(Math.abs(Date.now()-Date.parse(time))<60000);
      delete row.update.updatedAt;
    }
    return value;
  }
  for(const path of ['/api/updates','/api/updates?all=true',...['%40db','api','java','solo','%66rontend'].map(id=>'/api/services/'+id+'/updates?view=all')]){
    const expected=normalized(await read(reference,path,200));
    for(const identity of [observer,admin])assert.deepEqual(normalized(await read(api,path,200,identity)),expected);
    await read(api,path,401);
    passed.push(path);
  }
  // Use valid, confirmed bodies so a malformed request cannot mask authorization.
  const before=normalized(await read(api,'/api/updates',200,admin));
  for(const [path,body] of [
    ['/api/updates/check',{serviceId:'solo'}],
    ['/api/services/solo/update/download',{}],
    ['/api/services/solo/update/install',{confirm:true}]
  ]){
    for(const [credential,status] of [[null,401],[observer,403]]){
      const r=await fetch(api+path,{method:'POST',redirect:'error',signal:AbortSignal.timeout(5000),
        headers:{'content-type':'application/json',...(credential?{'x-service-lasso-admin-token':credential}:{})},
        body:JSON.stringify(body)});
      assert.equal(r.status,status,path);
      const text=await r.text();
      for(const secret of [root,admin,observer,sentinel])assert.ok(!text.includes(secret));
      assert.equal(JSON.parse(text).error,status===401?'authentication_required':'permission_denied');
      passed.push('deny '+status+' '+path);
    }
  }
  assert.deepEqual(normalized(await read(api,'/api/updates',200,admin)),before);
  async function post(path,body,status=200){
    const r=await fetch(api+path,{method:'POST',redirect:'error',signal:AbortSignal.timeout(5000),
      headers:{'content-type':'application/json','x-service-lasso-admin-token':admin},body:JSON.stringify(body)});
    assert.equal(r.status,status,path);
    const text=await r.text();
    for(const secret of [root,admin,observer,sentinel])assert.ok(!text.includes(secret));
    passed.push('admin '+status+' '+path);
    return JSON.parse(text);
  }
  await post('/api/updates/check',{serviceId:'solo'},503);
  assert.deepEqual(normalized(await read(api,'/api/updates',200,admin)),before);
  assert.equal(await owners[1].close(),true);
  owners.splice(1,1);
  work=join(root,'native-initialized');
  await writeFile(join(root,'UPDATE-HTTP-FIXTURE'),'generated-update-http-v1\n');
  execFileSync(join(bin,'examples/update-http-fixture'),[work],{stdio:'inherit'});
  // Normal catalog receipts containing generated local bytes, never a remote asset.
  const hash=data=>createHash('sha256').update(data).digest('hex');
  const prior='prior local selection',next='next local selection';
  const source={type:'github-release',repo:'fixture/catalog',tag:'v1'};
  const platform={assetName:'test.zip',archiveType:'zip',command:'fixture',sha256:hash(prior)};
  const selection={service_id:'pinned',version:'1',host:{platform:process.platform,arch:process.arch},
    platform_key:'default',repo:source.repo,tag:'v1',asset_name:'test.zip',archive_type:'zip',asset_url:null,
    sha256:hash(prior),checksum_asset:null,command:'fixture',args:[]};
  let nextCommand;
  for(const [value,data] of [[selection,prior],[{...selection,tag:'v2',sha256:hash(next)},next]]){
    const active=join(work,'.service-lasso/native-state/services/artifacts',hash(JSON.stringify(value)));
    const payload=join(active,'payload'),command=join(payload,'fixture');
    await mkdir(payload,{recursive:true,mode:0o700});
    await writeFile(command,data,{mode:0o600});
    await writeFile(join(active,'receipt.json'),JSON.stringify({selection:value,sha256:hash(data),size:data.length,
      root:payload,command,args:[],reused:false,files:{fixture:hash(data)}}));
    if(value.tag==='v2')nextCommand=command;
  }
  await mkdir(join(catalog,'pinned'));
  await writeFile(join(catalog,'pinned/service.json'),JSON.stringify({id:'pinned',name:'Pinned',enabled:false,version:'1',
    artifact:{kind:'archive',source,platforms:{default:platform}},
    updates:{mode:'install',track:'v2',candidate:{tag:'v2',sha256:hash(next)}}}));
  api=await launch(join(bin,'lasso-gateway'),[work,catalog,join(bin,'lasso-process-custodian'),join(bin,'lasso-api')],
    {PATH:'',SERVICE_LASSO_API_TOKEN:admin,LASSO_OBSERVER_TOKEN:observer});
  await post('/api/services/pinned/install',{confirm:true});
  await post('/api/services/pinned/update/install',{},409);
  await post('/api/services/pinned/update/install',{confirm:true,force:true},409);
  await post('/api/updates/check',{serviceId:42},400);
  await post('/api/updates/check',{serviceId:'absent'},404);
  await post('/api/services/%2F/update/download',{},400);
  await post('/api/services/pinned/update/download',{url:'https://example.invalid'},400);
  await post('/api/services/pinned/update/install',{confirm:true},409);
  let checked=await post('/api/updates/check',{serviceId:'pinned'});
  assert.equal(checked.action,'check');
  assert.equal(checked.services[0].result.status,'update_available');
  assert.equal(checked.services[0].recommendedAction,'download');
  assert.equal(checked.services[0].update.available.tag,'v2');
  // Corruption prevents download qualification without network access or active replacement.
  await writeFile(nextCommand,'tampered');
  await post('/api/services/pinned/update/download',{},409);
  assert.equal((await read(api,'/api/services/pinned/updates',200,admin)).update.state,'available');
  await writeFile(nextCommand,next);
  const downloaded=await post('/api/services/pinned/update/download',{});
  assert.equal(downloaded.update.state,'downloadedCandidate');
  assert.equal(downloaded.update.downloadedCandidate.tag,'v2');
  assert.equal(downloaded.archivePath,null);
  await writeFile(nextCommand,'tampered');
  await post('/api/services/pinned/update/install',{confirm:true},409);
  assert.equal((await read(api,'/api/services/pinned/updates',200,admin)).update.state,'downloadedCandidate');
  // Prior receipt still installs: a rejected replacement did not switch active selection.
  await post('/api/services/pinned/install',{confirm:true});
  await writeFile(nextCommand,next);
  const installed=await post('/api/services/pinned/update/install',{confirm:true});
  assert.equal(installed.update.state,'installed');
  assert.equal(installed.rollbackReadiness.status,'warning');
  assert.deepEqual(installed.rollbackReadiness.blocked,[]);
  assert.equal(installed.rollbackReadiness.checks.find(row=>row.id==='backup_availability').status,'ready');
  assert.equal((await post('/api/updates/check',{serviceId:'pinned'})).services[0].result.status,'latest');
  const all=await post('/api/updates/check',{});
  assert.equal(all.services.length,9);
  assert.ok(all.services.every(row=>['pinned','latest'].includes(row.result.status)));
  assert.equal(await owners[1].close(),true);
  owners.splice(1,1);
  api=await launch(join(bin,'lasso-gateway'),[work,catalog,join(bin,'lasso-process-custodian'),join(bin,'lasso-api')],
    {PATH:'',SERVICE_LASSO_API_TOKEN:admin,LASSO_OBSERVER_TOKEN:observer});
  assert.equal((await read(api,'/api/services/pinned/updates',200,admin)).update.state,'installed');
  passed.push('reopen persisted installed ledger');
    await read(api,'/api/services/absent/updates',404,admin);
  for(const bad of ['%2F','a%5Cb','%00','%GG','%2540db']){
    await read(api,'/api/services/'+bad+'/updates',400,admin);
    passed.push(bad);
  }
  proofReady=true;
}finally{
  const closed=await Promise.allSettled(owners.map(owner=>owner.close()));
  if(closed.some(result=>result.status!=='fulfilled'||!result.value)){
    console.error('Retained unconfirmed update owners at '+root);
    throw new Error('update listener shutdown failed');
  }
  if(proofReady){
    execFileSync(join(bin,'examples/update-http-fixture'),[work,'inspect'],{stdio:'inherit'});
    passed.push('persisted active selection, success/failure audit and Inbox');
    if(oldBin){
      const controller=operation=>execFileSync(join(bin,'examples/release-policy-fixture'),
        [work,catalog,join(bin,'lasso-process-custodian'),operation],{stdio:'inherit'});
      controller('restore');
      const old=fixture(join(oldBin,'lasso-gateway'),
        [work,catalog,join(oldBin,'lasso-process-custodian'),join(oldBin,'lasso-api')],
        {PATH:'',SERVICE_LASSO_API_TOKEN:admin,LASSO_OBSERVER_TOKEN:observer});
      try{
        const origin=await old.ready;
        const headers={'content-type':'application/json','x-service-lasso-admin-token':admin};
        let response=await fetch(origin+'/api/services/pinned/updates',{headers,signal:AbortSignal.timeout(5000)});
        assert.equal(response.status,200);
        const restored=await response.json();
        assert.equal(restored.update.state,'downloadedCandidate');
        assert.equal(restored.update.downloadedCandidate.tag,'v2');
        response=await fetch(origin+'/api/services/pinned/update/install',{
          method:'POST',headers,body:JSON.stringify({confirm:true}),signal:AbortSignal.timeout(5000)});
        assert.equal(response.status,200);
        assert.equal((await response.json()).update.state,'installed');
      }finally{
        assert.equal(await old.close(),true,'old reader shutdown');
      }
      controller('deny-stale');
      passed.push('actual old reader opens restored state, changes selection, new reader refuses stale snapshot');
    }
  }
  await rm(root,{recursive:true,force:true});
}
console.log(JSON.stringify({ok:true,passed,limits:['generated verified local receipts; no hosted acquisition','verified stopped snapshots; live force and managed lifecycle/hooks refused (#2395)','full legacy response and orchestration parity remain separately qualified']}));
