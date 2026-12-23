// Compare complete HTTP bodies from two real isolated listeners.
import assert from 'node:assert/strict';
import {once} from 'node:events';
import {spawn} from 'node:child_process';
import {randomBytes} from 'node:crypto';
import {mkdir,mkdtemp,writeFile,rm} from 'node:fs/promises';
import {join,isAbsolute} from 'node:path';
import {tmpdir} from 'node:os';
import {createInterface} from 'node:readline';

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
const {startApiServer}=await import('../../dist/server/index.js');
let ref,child,exit;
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
  ref=await startApiServer({workspaceRoot:join(root,'reference'),servicesRoot:catalog,host:'127.0.0.1',port:0,
    autostart:false,monitor:false,updateScheduler:false});
  child=spawn(join(bin,'lasso-gateway'),[work,catalog,join(bin,'lasso-process-custodian'),join(bin,'lasso-api')],
    {stdio:['pipe','pipe','inherit'],env:{PATH:'',SERVICE_LASSO_API_TOKEN:admin,LASSO_OBSERVER_TOKEN:observer}});
  child.stdin.on('error',()=>{});
  exit=once(child,'exit');
  const [line]=await once(createInterface({input:child.stdout}),'line',{signal:AbortSignal.timeout(12000)});
  const {api,event}=JSON.parse(line);
  assert.equal(event,'ready');
  assert.match(api,/^http:\/\/127\.0\.0\.1:\d+$/);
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
    const expected=normalized(await read(ref.url,path,200));
    for(const identity of [observer,admin])assert.deepEqual(normalized(await read(api,path,200,identity)),expected);
    await read(api,path,401);
    passed.push(path);
  }
  await read(api,'/api/services/absent/updates',404,admin);
  for(const bad of ['%2F','a%5Cb','%00','%GG','%2540db']){
    await read(api,'/api/services/'+bad+'/updates',400,admin);
    passed.push(bad);
  }
}finally{
  const closed=await Promise.allSettled([ref?.stop(),(async()=>{
  if(child){
    child.stdin.end();
    const timer=setTimeout(()=>child.kill('SIGKILL'),10000);
    try{assert.equal((await exit)[0],0);}finally{clearTimeout(timer);}
  }
  })()]);
  if(closed.some(r=>r.status==='rejected')){
    console.error('Retained unconfirmed diagnostic owners at '+root);
    throw new Error('update listener shutdown failed');
  }
  await rm(root,{recursive:true,force:true});
}
console.log(JSON.stringify({ok:true,passed}));
