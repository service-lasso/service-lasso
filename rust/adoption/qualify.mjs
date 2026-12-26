// Development-only external controller. Never accepts a source workspace.
import assert from 'node:assert/strict';
import {createHash,randomBytes} from 'node:crypto';
import {spawn} from 'node:child_process';

import {chmod,copyFile,cp,lstat,mkdir,mkdtemp,readFile,readdir,rm,writeFile} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {createServer,createConnection} from 'node:net';
import {once} from 'node:events';
import {join,resolve} from 'node:path';

import {startApiServer} from '../../dist/server/index.js';
import {getWorkspaceLifecycleLockPath,withWorkspaceLifecycleLock} from '../../dist/runtime/process/registry.js';

const binaryRoot=resolve(process.argv[2]);
const root=await mkdtemp(join(tmpdir(),'lasso-rehearsal-'));
const work=join(root,'legacy');
const services=join(root,'services');
const native=join(root,'native');
const backup=join(root,'backup');
const bin=join(root,'install');
const report={host:process.platform,arch:process.arch,artifacts:{},checks:[]};
const token=()=>randomBytes(32).toString('hex');
const digest=b=>createHash('sha256').update(b).digest('hex');

async function tree(base,dir='',result={}){
  for (const name of (await readdir(join(base,dir))).sort()){
    const path=join(dir,name), full=join(base,path);
    if (full===getWorkspaceLifecycleLockPath(work)) continue;
    const stat=await lstat(full);
    if(stat.isDirectory()) await tree(base,path,result);
    else {
      assert.ok(stat.isFile() && stat.nlink===1,'ambiguous backup member');
      result[path]=digest(await readFile(full));
    }
  }
  return result;
}
async function reference(){
  const api=await startApiServer({port:0,workspaceRoot:work,servicesRoot:services,version:'0.1.0'});
  try {
    const result=await fetch(api.url+'/api/services');
    assert.equal(result.status,200);
    return (await result.json()).services.map(({id,name})=>({id,name}));
  } finally {await api.stop();}
}
let disposable=false;
async function deadline(promise,ms=10000){
  let timer;
  try {
    return await Promise.race([promise,new Promise((_,reject)=>{
      timer=setTimeout(()=>reject(new Error('native process deadline')),ms);
    })]);
  } finally {clearTimeout(timer);}
}
function own(proc){
  const state={proc,stderr:'',bytes:0};
  const closed=new Promise(resolve=>{
    proc.once('close',code=>resolve(code));
    proc.once('error',()=>resolve(null));
  });
  proc.stdin.on('error',()=>{});
  proc.stderr.on('data',chunk=>{
    state.bytes+=chunk.length;
    if(state.bytes<=8192) state.stderr+=chunk.toString('utf8');
  });
  const ready=new Promise(resolve=>{
    let line=Buffer.alloc(0),done=false;
    proc.stdout.on('data',chunk=>{
      if(done)return;
      const end=chunk.indexOf(10);
      const bytes=end<0?chunk:chunk.subarray(0,end);
      if(line.length+bytes.length>16384){done=true;resolve(null);return;}
      line=Buffer.concat([line,bytes]);
      if(end>=0){done=true;resolve(line.toString('utf8'));}
    });
    proc.stdout.once('end',()=>resolve(null));
  });
  return Object.assign(state,{closed,ready});
}
async function stop(owner){
  owner.proc.stdin.end();
  try {return await deadline(owner.closed);}
  catch(error){
    if(owner.proc.exitCode===null && owner.proc.signalCode===null)owner.proc.kill('SIGKILL');
    try {await deadline(owner.closed,3000);}
    finally {
      for(const pipe of owner.proc.stdio)pipe?.destroy();
      owner.proc.unref();
    }
    throw error;
  }
}
let port;
async function probe(){
  const socket=createConnection({host:'127.0.0.1',port});
  try {
    await deadline((async()=>{
      const expected=Buffer.from('owned-health\n');
      let offset=0;
      for await (const chunk of socket){
        assert.ok(offset+chunk.length<=expected.length);
        assert.ok(chunk.equals(expected.subarray(offset,offset+chunk.length)));
        offset+=chunk.length;
      }
      assert.equal(offset,expected.length);
    })(),1500);
  } finally {socket.destroy();}
}
async function runNative(){
  const admin=token();
  const args=[native,services,join(bin,'lasso-process-custodian'),join(bin,'lasso-api')];
  const env={PATH:bin,SERVICE_LASSO_API_TOKEN:admin,LASSO_OBSERVER_TOKEN:token()};
  const start=()=>spawn(join(bin,'lasso-gateway'),args,{env,cwd:native,stdio:['pipe','pipe','pipe']});
  const owner=own(start());
  let contender;
  try {
    const line=await deadline(owner.ready);
    assert.ok(line,'missing or excessive readiness');
    const {api,event}=JSON.parse(line);
    assert.equal(event,'ready');
    const url=new URL(api);
    assert.ok(url.protocol==='http:' && url.hostname==='127.0.0.1' && Number(url.port)>0 && api===url.origin,'invalid local endpoint');
    const get=async (path,mutate=false)=>{
      const resp=await fetch(api+path,{redirect:'error',headers:{'x-service-lasso-admin-token':admin,'content-type':'application/json'},
        method:mutate?'POST':'GET',body:mutate?'{"confirm":true}':undefined,signal:AbortSignal.timeout(10000)});
      assert.equal(resp.status,200);
      return resp.json();
    };
    contender=own(start());
    const code=await deadline(contender.closed);
    assert.ok(code>0 && contender.bytes<=8192 && contender.stderr.includes('workspace lease is already held'),'missing lease denial');
    report.checks.push('second native owner refused');
    const rows=(await get('/api/services')).services.map(({id,name})=>({id,name}));
    assert.deepEqual(rows,report.before);
    const first=await get('/api/services/demo/start',true);
    assert.equal(first.state.running,true);
    const times=[];
    for(let i=0;i<100;i++){
      const now=performance.now();
      const {services:items}=await get('/api/services');
      assert.equal(items[0].lifecycle.pid,first.state.runtime.pid);
      times.push(performance.now()-now);
      await probe();
    }
    times.sort((a,b)=>a-b);
    report.localReadMs={samples:times.length,median:times[49],p95:times[94],max:times[99]};
    report.checks.push('100 stable PID reads with independent TCP health replies');
    assert.equal((await get('/api/services/demo/stop',true)).state.running,false);
    await assert.rejects(probe(),{code:'ECONNREFUSED'});
  } finally {
    const results=await Promise.allSettled([stop(owner),...(contender?[stop(contender)]:[])]);
    assert.ok(results.every(r=>r.status==='fulfilled'),'unconfirmed shutdown');
    assert.equal(results[0].value,0,'native owner did not close cleanly');
    assert.equal(owner.bytes,0,'native stderr during handover');
  }
}
try {
  for(const dir of [work,native,bin,join(services,'demo')])await mkdir(dir,{recursive:true,mode:0o700});
  for(const name of ['lasso-gateway','lasso-api','lasso-process-custodian','lasso-process-fixture']){
    const src=join(binaryRoot,name),dest=join(bin,name);
    await copyFile(src,dest);
    await chmod(dest,0o500);
    report.artifacts[name]=digest(await readFile(dest));
    assert.equal(report.artifacts[name],digest(await readFile(src)));
  }
  const listener=createServer();
  listener.listen(0,'127.0.0.1');
  await once(listener,'listening');
  port=listener.address().port;
  listener.close();
  await once(listener,'close');
  await writeFile(join(services,'demo','service.json'),JSON.stringify({
    id:'demo',name:'Native demo',description:'Disposable adoption fixture',
    executable:join(bin,'lasso-process-fixture'),args:['health','127.0.0.1:${SERVICE_PORT}'],enabled:true,
    ports:{service:port},healthchecks:[{id:'tcp',type:'tcp',host:'127.0.0.1',port}]
  }));
  report.before=await reference();
  assert.deepEqual(report.before,[{id:'demo',name:'Native demo'}]);
  report.checks.push('original TypeScript owner stopped');
  await withWorkspaceLifecycleLock(work,async()=>{
    await cp(work,backup,{recursive:true,filter:p=>p!==getWorkspaceLifecycleLockPath(work)});
    const snapshot=await tree(work);
    assert.ok(Object.keys(snapshot).length>0);
    assert.deepEqual(await tree(backup),snapshot);
    report.backupFiles=Object.keys(snapshot).length;
    const catalog=await tree(services);
    const results=await Promise.allSettled([runNative(),assert.rejects(withWorkspaceLifecycleLock(work,async()=>assert.fail('concurrent writer admitted')),/Timed out waiting for workspace lifecycle lock/)]);
    for(const r of results)if(r.status==="rejected")throw r.reason;
    assert.deepEqual(await tree(work),snapshot);
    assert.deepEqual(await tree(services),catalog);
    assert.deepEqual(await tree(backup),snapshot);
    report.checks.push('legacy writer excluded and original bytes preserved');
  });
  report.after=await reference();
  assert.deepEqual(report.after,report.before);
  report.checks.push('original owner reopens with same service identities');
  console.log(JSON.stringify(report,null,2));
  disposable=true;
} finally {
  if(disposable)await rm(root,{recursive:true,force:true});
  else console.error('Preserved failed rehearsal',root);
}
