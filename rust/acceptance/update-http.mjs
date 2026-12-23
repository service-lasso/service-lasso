// Compare complete HTTP bodies from two real isolated listeners.
import assert from 'node:assert/strict';
import {fixture} from './http-fixtures.mjs';
import {randomBytes} from 'node:crypto';
import {mkdir,mkdtemp,writeFile,rm} from 'node:fs/promises';
import {join,isAbsolute} from 'node:path';
import {tmpdir} from 'node:os';
import {fileURLToPath} from 'node:url';

const bin=process.argv[2];
assert.ok(bin && isAbsolute(bin));
const root=await mkdtemp(join(tmpdir(),'lasso-update-http-'));
const catalog=join(root,'catalog'),work=join(root,'native');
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
  const api=await launch(join(bin,'lasso-gateway'),[work,catalog,join(bin,'lasso-process-custodian'),join(bin,'lasso-api')],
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
  await read(api,'/api/services/absent/updates',404,admin);
  for(const bad of ['%2F','a%5Cb','%00','%GG','%2540db']){
    await read(api,'/api/services/'+bad+'/updates',400,admin);
    passed.push(bad);
  }
}finally{
  const closed=await Promise.allSettled(owners.map(owner=>owner.close()));
  if(closed.some(result=>result.status!=='fulfilled'||!result.value)){
    console.error('Retained unconfirmed update owners at '+root);
    throw new Error('update listener shutdown failed');
  }
  await rm(root,{recursive:true,force:true});
}
console.log(JSON.stringify({ok:true,passed}));
