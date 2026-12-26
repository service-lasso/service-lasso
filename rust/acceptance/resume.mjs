// Native operator HTTP is cursor-based. The reference MCP transport is stateless.
import assert from 'node:assert/strict';
import {spawn} from 'node:child_process';
import {randomBytes} from 'node:crypto';
import {once} from 'node:events';
import {mkdtemp,mkdir,writeFile,rm} from 'node:fs/promises';
import {request} from 'node:http';
import {tmpdir} from 'node:os';
import {join,isAbsolute} from 'node:path';
import {createInterface} from 'node:readline';
import {setTimeout as delay} from 'node:timers/promises';

const bin=process.argv[2];
assert.ok(bin && isAbsolute(bin) && process.platform==='linux');
const root=await mkdtemp(join(tmpdir(),'lasso-resume-'));
const workspace=join(root,'workspace'),services=join(root,'services');
const credential=()=>randomBytes(32).toString('hex');
const admin=credential(),observer=credential();
await mkdir(workspace,{mode:0o700});
await mkdir(join(services,'demo'),{recursive:true});
await writeFile(join(services,'demo/service.json'),JSON.stringify({
  id:'demo',name:'demo',executable:join(bin,'lasso-process-fixture'),args:['capture']
}));
const child=spawn(join(bin,'lasso-gateway'),[workspace,services,join(bin,'lasso-process-custodian'),join(bin,'lasso-api')],
  {env:{PATH:'',SERVICE_LASSO_API_TOKEN:admin,LASSO_OBSERVER_TOKEN:observer},stdio:['pipe','pipe','inherit']});
const exit=once(child,'exit');
child.stdin.on('error',()=>{});
const lines=createInterface({input:child.stdout});
const event=async()=>JSON.parse((await once(lines,'line',{signal:AbortSignal.timeout(15000)}))[0]);
let complete=false;
try {
  const {api,event:ready,pid,epoch}=await event();
  assert.equal(ready,'ready');
  assert.match(api,/^http:\/\/127\.0\.0\.1:\d+$/);
  const logs='/api/operator/v2/services/demo/logs';
  // Disable socket pooling. Each page is an independent request.
  const call=(path,token,status,body,abandon=false)=>new Promise((resolve,reject)=>{
    const req=request(api+path,{agent:false,method:body?'POST':'GET',signal:AbortSignal.timeout(8000),
      headers:{...(token?{'x-service-lasso-admin-token':token}:{}),'content-type':'application/json'}},res=>{
      if(res.statusCode!==status){res.resume();reject(new Error(path.split('?')[0]+' returned '+res.statusCode));return;}
      if(abandon){res.destroy();resolve();return;}
      let bytes='';
      res.setEncoding('utf8');
      res.on('data',chunk=>{bytes+=chunk;if(bytes.length>262144)res.destroy(new Error('unbounded page'));});
      res.on('error',reject);
      res.on('end',()=>{try{resolve(JSON.parse(bytes))}catch(error){reject(error)}});
    });
    req.on('error',reject);
    req.end(body&&JSON.stringify(body));
  });
  const login=async()=> (await call('/api/runtime/auth/local',null,200,{method:'token',token:admin})).session.token;
  const session=await login();
  const mutate=async action=>(await call('/api/services/demo/'+action,admin,200,{confirm:true})).state;
  const service=await mutate('start');
  let expected;
  for(let n=0;n<100;n++){
    expected=(await call(logs,session,200)).data;
    if(expected.rows.length===3)break;
    await delay(25);
  }
  assert.equal(expected.rows.length,3);
  const page=(await call(logs+'?limit=1',session,200)).data;
  assert.ok(page.nextCursor);
  const next=logs+'?limit=1&cursor='+page.nextCursor;
  await call(next,observer,403);
  await call(next,session,200,null,true);
  await Promise.all(Array.from({length:12},()=>call(next,session,200,null,true)));
  const recovered=event();
  process.kill(pid,'SIGKILL');
  const worker=await recovered;
  assert.equal(worker.event,'recovered');
  assert.ok(worker.epoch>epoch && worker.pid!==pid);
  assert.equal((await call('/api/services',session,200)).services[0].lifecycle.pid,service.pid);
  const second=(await call(next,session,200)).data;
  assert.equal(second.snapshotId,page.snapshotId);
  assert.ok(second.nextCursor);
  const last=(await call(logs+'?limit=1&cursor='+second.nextCursor,session,200)).data;
  assert.equal(last.nextCursor,null);
  assert.deepEqual([...last.rows,...second.rows,...page.rows],expected.rows);
  assert.equal(new Set(expected.rows.map(r=>r.rowId)).size,3);
  await call(next+'&stream=stderr',session,410);
  await call(logs+'?limit=51',session,400);
  await call('/api/runtime/auth/logout',session,200,{});
  await call(next,session,401);
  const fresh=await login();
  assert.deepEqual((await call(next,fresh,200)).data.rows,second.rows);
  const replacement=await mutate('restart');
  assert.notEqual(replacement.pid,service.pid);
  await call(next,fresh,410);
  await mutate('stop');
  complete=true;
}finally{
  child.stdin.end();
  const timer=setTimeout(()=>child.kill('SIGKILL'),10000);
  try{assert.equal((await exit)[0],0);}finally{clearTimeout(timer);}
  if(complete)await rm(root,{recursive:true,force:true});
  else console.error('Retained failed cursor proof',root);
}
console.log(JSON.stringify({ok:true,trial:process.argv[3],pages:3,abandoned:13,workerRecovered:true,logoutRevoked:true,priorRunExpired:true}));
