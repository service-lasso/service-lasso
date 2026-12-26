// Compare complete HTTP bodies from two real isolated listeners.
import assert from 'node:assert/strict';
import {once} from 'node:events';
import {spawn} from 'node:child_process';
import {randomBytes} from 'node:crypto';
import {createServer} from 'node:net';
import {mkdir,mkdtemp,writeFile,rm} from 'node:fs/promises';
import {join,isAbsolute} from 'node:path';
import {tmpdir} from 'node:os';
import {createInterface} from 'node:readline';

const bin=process.argv[2];
assert.ok(bin && isAbsolute(bin));
const root=await mkdtemp(join(tmpdir(),'lasso-dependency-http-'));
const catalog=join(root,'catalog'),work=join(root,'native');
const token=()=>randomBytes(32).toString('hex');
const restricted=token(),admin=token(),observer=token(),sentinel=token();
for(const key of Object.keys(process.env))
  if(/^(SERVICE_LASSO_|LASSO_)/.test(key))delete process.env[key];
for(const key of ['HOME','USERPROFILE','XDG_CONFIG_HOME','XDG_STATE_HOME'])process.env[key]=root;
const {startApiServer}=await import('../../dist/server/index.js');
let ref,child,exit;
const passed=[];
const managed=process.argv.includes('--managed-http');
const marker=join(root,'wrong-status');
const checks=[{id:'alive',type:'process'},
  {id:'web',type:'http',url:'http://127.0.0.1:${SERVICE_PORT}/health',expected_status:200},
  {id:'extra',type:'process',required:false}];
try{
  const listener=createServer(socket=>socket.destroy());
  listener.listen(0,'127.0.0.1');
  await once(listener,'listening');
  const port=listener.address().port;
  await new Promise(resolve=>listener.close(resolve));
  await mkdir(work,{mode:0o700});
  for(const [id,deps] of Object.entries({'@db':[],api:['@db'],cache:['@db'],frontend:['cache','api'],leaf:['frontend'],solo:[],java:[],consumer:['api']})){
    await mkdir(join(catalog,id),{recursive:true});
    await writeFile(join(catalog,id,'service.json'),JSON.stringify({
      id,name:id+' service',description:'Generated',depend_on:deps,executable:join(bin,'lasso-process-fixture'),
      ...(id==='java'?{role:'provider',provides:{java:'17.0.18'},serviceorder:5}:{}),
      ...(id==='solo'?{ports:{service:port},healthchecks:[
        {id:'primary',type:'process',retries:3,interval:1000},
        {id:'extra',type:'process',required:false},
        {id:'secondary',type:'process'}]}:{}),
      ...(id==='java'?{healthchecks:[{id:'version',type:'process'}]}:{}),
      ...(id==='cache'?{healthchecks:[{id:'optional',type:'process',required:false}]}:{}),
      ...(id==='leaf'?{enabled:false}:{}),
      ...(id==='api'?{serviceorder:10}:{}),
      ...(id==='consumer'?{requires:{java:'>=17'}}:{}),
      ...(managed && id==='solo'?{healthchecks:checks}:{}),
      args:managed && id==='solo'?['diagnostic-http',String(port),marker]:['sleep'],env:{PRIVATE_VALUE:sentinel}
    }));
  }
  ref=await startApiServer({workspaceRoot:join(root,'reference'),servicesRoot:catalog,host:'127.0.0.1',port:0,
    autostart:false,monitor:false,updateScheduler:false});
  child=spawn(join(bin,'lasso-gateway'),[work,catalog,join(bin,'lasso-process-custodian'),join(bin,'lasso-api')],
    {stdio:['pipe','pipe','inherit'],env:{PATH:'',SERVICE_LASSO_API_TOKEN:admin,LASSO_OBSERVER_TOKEN:observer,LASSO_MCP_READ_TOKEN:restricted}});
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
    for(const secret of [root,admin,observer,sentinel,restricted])assert.ok(!text.includes(secret));
    return JSON.parse(text);
  }
  const diag="/api/diagnostics/dependencies";
  const command=async action=>{
    const response=await fetch(api+'/api/services/solo/'+action,{method:'POST',
      signal:AbortSignal.timeout(5000),headers:{'x-service-lasso-admin-token':admin,
      'content-type':'application/json'},body:JSON.stringify({confirm:true})});
    assert.equal(response.status,200);
    return (await response.json()).state;
  };
  if(managed){
    const {evaluateServiceHealth}=await import('../../dist/runtime/health/evaluateHealth.js');
    const unavailable=async()=>assert.equal((await read(api,diag,503,observer)).code,'diagnostic_profile_unavailable');
    await unavailable();
    const active=await command('start');
    await read(api,diag,401);
    await read(api,diag,401,restricted);
    const manifest={healthchecks:checks.map(c=>c.type==='http'?
      {...c,url:'http://127.0.0.1:'+port+'/health'}:c),ports:{service:port}};
    for(const healthy of [true,false]){
      if(!healthy)await writeFile(marker,'fail');
      const expected=await evaluateServiceHealth(manifest,{running:true,runtime:{pid:active.pid,ports:manifest.ports}});
      assert.equal(expected.healthy,healthy);
      for(const auth of [admin,observer]){
        const row=(await read(api,diag,200,auth)).diagnostics.services.find(r=>r.id==='solo');
        assert.deepEqual(row.health,expected);
      }
    }
    await command('stop');
    await unavailable();
    let connections=0;
    listener.on('connection',()=>connections++);
    listener.listen(port,'127.0.0.1');
    await once(listener,'listening');
    try {await unavailable();assert.equal(connections,0);}
    finally{await new Promise(resolve=>listener.close(resolve));}
    passed.push('managed-health','status-mismatch','unowned-refusal');
  }else{
  // The native executable is already present. Seed the same lifecycle fact
  // in the disposable reference store, which defaults to a cold install.
  const {getLifecycleState,setLifecycleState}=await import('../../dist/runtime/lifecycle/store.js');
  const initial=(await read(ref.url,diag,200)).diagnostics;
  assert.ok(initial.services.every(row=>!row.installed));
  for(const {id} of initial.services) setLifecycleState(id,{...getLifecycleState(id),installed:true});
  const expectedDiag=await read(ref.url,diag,200);
  for(const identity of [admin,observer])assert.deepEqual(await read(api,diag,200,identity),expectedDiag);
  await read(api,diag,401);
  await read(api,diag,401,restricted);
  assert.deepEqual(await read(api,diag+'?view=all',200,observer),expectedDiag);
  const active=await command('start');
  const service=async()=> (await read(api,diag,200,observer)).diagnostics.services.find(r=>r.id==='solo');
  const running=await service();
  assert.equal(running.readiness,'running');
  assert.equal(running.health.detail,'All required healthchecks passed.');
  assert.deepEqual(running.health.checks.map(c=>c.id),['primary','extra','secondary']);
  for(const check of running.health.checks)assert.equal(check.detail,'Service is running with pid '+active.pid+'.');
  const health=id=>expectedDiag.diagnostics.services.find(r=>r.id===id).health;
  assert.equal(health('java').type,'provider');
  assert.equal(health('cache').healthy,true);
  assert.equal(health('solo').detail,'Required healthcheck(s) failed: primary, secondary.');
  await command('stop');
  listener.listen(port,'127.0.0.1');
  await once(listener,'listening');
  try {
    const blocked=await service();
    assert.equal(blocked.blockingReason,'port_occupied');
    assert.deepEqual(blocked.blockers,['Port '+port+' is already occupied.']);
  } finally {await new Promise(resolve=>listener.close(resolve));}
  assert.equal((await service()).readiness,'ready');
  assert.deepEqual((await service()).health,health('solo'));
  passed.push(diag);
  for(const path of ['/api/dependencies','/api/dependencies?view=full',...['%40db','api','java','solo','absent','%66rontend'].map(id=>'/api/dependencies/'+id+'/dependents?view=all')]){
    const expected=await read(ref.url,path,200);
    for(const identity of [observer,admin])assert.deepEqual(await read(api,path,200,identity),expected);
    await read(api,path,401);
    passed.push(path);
  }
  for(const bad of ['%2F','a%5Cb','%00','%GG','%2540db']){
    await read(api,'/api/dependencies/'+bad+'/dependents',400,admin);
    passed.push(bad);
  }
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
    throw new Error('diagnostic listener shutdown failed');
  }
  await rm(root,{recursive:true,force:true});
}
console.log(JSON.stringify({ok:true,passed}));
