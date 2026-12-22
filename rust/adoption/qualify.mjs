// Development-only external controller. Never accepts a source workspace.
import assert from 'node:assert/strict';
import {createHash,randomBytes} from 'node:crypto';
import {spawn} from 'node:child_process';
import {once} from 'node:events';
import {chmod,copyFile,cp,lstat,mkdir,mkdtemp,readFile,readdir,rm,writeFile} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {join,resolve} from 'node:path';
import {createInterface} from 'node:readline';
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
async function runNative(){
  const admin=token();
  const args=[native,services,join(bin,'lasso-process-custodian'),join(bin,'lasso-api')];
  const env={PATH:bin,SERVICE_LASSO_API_TOKEN:admin,LASSO_OBSERVER_TOKEN:token()};
  const start=()=>spawn(join(bin,'lasso-gateway'),args,{env,cwd:native,stdio:['pipe','pipe','pipe']});
  const proc=start(), closed=once(proc,'exit');
  const errors=[];proc.stderr.on('data',chunk=>errors.push(chunk));
  try {
    const [line]=await once(createInterface({input:proc.stdout}),'line',{signal:AbortSignal.timeout(10000)});
    const {api}=JSON.parse(line);
    const get=async (path,mutate=false)=>{
      const resp=await fetch(api+path,{headers:{'x-service-lasso-admin-token':admin,'content-type':'application/json'},
        method:mutate?'POST':'GET',body:mutate?'{"confirm":true}':undefined,signal:AbortSignal.timeout(10000)});
      assert.equal(resp.status,200);
      return resp.json();
    };
    const other=start();
    const otherExit=once(other,'exit',{signal:AbortSignal.timeout(10000)});
    other.stdin.end();
    const [code]=await otherExit;
    assert.ok(code>0,'second supervisor admitted');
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
    }
    times.sort((a,b)=>a-b);
    report.localReadMs={samples:times.length,median:times[49],p95:times[94],max:times[99]};
    report.checks.push('same service identity over 100 reads');
    assert.equal((await get('/api/services/demo/stop',true)).state.running,false);
  } finally {
    proc.stdin.end();
    const [code]=await closed;
    assert.equal(code,0,'native owner did not close cleanly');
    assert.equal(errors.length,0,'native stderr during handover');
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
  await writeFile(join(services,'demo','service.json'),JSON.stringify({
    id:'demo',name:'Native demo',description:'Disposable adoption fixture',
    executable:join(bin,'lasso-process-fixture'),args:['sleep'],enabled:true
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
    await Promise.all([runNative(),assert.rejects(withWorkspaceLifecycleLock(work,async()=>assert.fail('concurrent writer admitted')),/Timed out waiting for workspace lifecycle lock/)]);
    assert.deepEqual(await tree(work),snapshot);
    assert.deepEqual(await tree(services),catalog);
    assert.deepEqual(await tree(backup),snapshot);
    report.checks.push('legacy writer excluded and original bytes preserved');
  });
  report.after=await reference();
  assert.deepEqual(report.after,report.before);
  report.checks.push('original owner reopens with same service identities');
  console.log(JSON.stringify(report,null,2));
} finally {
  await rm(root,{recursive:true,force:true});
}
