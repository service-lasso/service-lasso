// Generated workspace only. No caller-selected source or destination.
import assert from 'node:assert/strict';
import {mkdtemp,mkdir,readFile,writeFile,rm,chmod,symlink,unlink} from 'node:fs/promises';
import {spawn,spawnSync} from 'node:child_process';
import {join,isAbsolute} from 'node:path';
import {tmpdir} from 'node:os';
import {once} from 'node:events';
import {createInterface} from 'node:readline';
import {randomBytes} from 'node:crypto';
import {readRuntimeStartupSettings,writeRuntimeStartupSettings} from '../../../dist/runtime/startup/settings.js';
import {withWorkspaceLifecycleLock} from '../../../dist/runtime/process/registry.js';

const bin=process.argv[2];
assert.ok(bin && isAbsolute(bin) && process.platform==='linux');
const root=await mkdtemp(join(tmpdir(),'lasso-migration-startup-'));
const legacy=join(root,'legacy'),native=join(root,'native'),catalog=join(root,'catalog');
const previous=join(root,'previous-reader'),program=join(bin,'lasso-migration-rehearsal');
const source=join(legacy,'.service-lasso/runtime-startup-settings.json');
const manifest=join(catalog,'demo/service.json');
const call=(command,args=[],error)=>{
  const p=spawnSync(program,[root,'startup-'+command,...args.map(String)],{
    env:{PATH:''},timeout:10000,encoding:'utf8'});
  assert.ifError(p.error);
  assert.equal(p.status,error?1:0,p.stderr);
  if(error) return assert.match(p.stderr,error);
  return JSON.parse(p.stdout);
};
async function gateway(enabled) {
  const admin=randomBytes(32).toString('hex');
  const child=spawn(join(bin,'lasso-gateway'),[native,catalog,join(bin,'lasso-process-custodian'),join(bin,'lasso-api')],
    {env:{PATH:'',SERVICE_LASSO_API_TOKEN:admin,LASSO_OBSERVER_TOKEN:randomBytes(32).toString('hex')},stdio:['pipe','pipe','inherit']});
  child.stdin.on('error',()=>{});
  const exit=once(child,'exit');
  try {
    const [line]=await once(createInterface({input:child.stdout}),'line',{signal:AbortSignal.timeout(10000)});
    const {api,event}=JSON.parse(line);
    assert.equal(event,'ready');
    assert.match(api,/^http:\/\/127\.0\.0\.1:\d+$/);
    const response=await fetch(api+'/api/services',{headers:{'x-service-lasso-admin-token':admin},redirect:'error',signal:AbortSignal.timeout(5000)});
    assert.equal(response.status,200);
    const {services}=await response.json();
    assert.deepEqual(services.map(s=>s.id),['demo']);
    const pid=services[0].lifecycle.pid;
    assert.equal(Number.isInteger(pid)&&pid>1,enabled);
    if(enabled)process.kill(pid,0);
  } finally {
    child.stdin.end();
    const timer=setTimeout(()=>child.kill('SIGKILL'),10000);
    try {assert.equal((await exit)[0],0);} finally {clearTimeout(timer);}
  }
}
let done=false;
try {
  for(const dir of [legacy,native,join(root,'service/.state'),join(catalog,'demo'),join(previous,'.service-lasso')])
    await mkdir(dir,{recursive:true,mode:0o700});
  await writeFile(join(root,'REHEARSAL'),'generated-only-v1\n',{mode:0o600});
  const service=JSON.stringify({id:'demo',name:'Demo',autostart:true,executable:join(bin,'lasso-process-fixture'),args:['health','127.0.0.1:0']});
  await writeFile(manifest,service);
  await writeRuntimeStartupSettings(legacy,{autostart:true});
  const original=await readFile(source);
  await withWorkspaceLifecycleLock(legacy,async()=>{
    await writeFile(source,'{"autostart":true}');
    call('plan',[],/unsupported startup/);
    await writeFile(source,original);
    await chmod(source,0o644);
    call('plan',[],/private settings/);
    await chmod(source,0o600);
    call('import',[call('plan').approval,0],/clean native shutdown/);
    await gateway(false);
    const {approval,generation}=call('plan');
    assert.ok(generation>0);
    call('import',['wrong',generation],/unapproved/);
    await writeFile(manifest,service.replace('Demo','Changed'));
    call('import',[approval,generation],/plan changed/);
    await writeFile(manifest,service);
    assert.deepEqual(call('import',[approval,generation]),{generation:generation+1,enabled:true});
    await gateway(true);
    let next=call('plan').generation;
    call('disable',[approval,1],/stale/);
    assert.equal(call('disable',[approval,next]).enabled,false);
    await gateway(false);
    next=call('plan').generation;
    assert.equal(call('import',[approval,next]).enabled,false);
    const exportArgs=[approval,next];
    const out=join(previous,'.service-lasso/runtime-startup-settings.json');
    await symlink(source,out);
    call('export',exportArgs,/redirected/);
    await unlink(out);
    const child=spawn(program,[root,'startup-export',approval,String(next),'RestoreStaged'],{env:{PATH:''},stdio:['ignore','pipe','inherit']});
    const exit=once(child,'exit');
    try {
      const [line]=await once(createInterface({input:child.stdout}),'line',{signal:AbortSignal.timeout(10000)});
      assert.equal(line,'PAUSED RestoreStaged');
      call('export',exportArgs,/workspace lease/);
    }finally{child.kill('SIGKILL');await exit;}
    call('export',exportArgs);
    call('export',exportArgs);
    assert.equal((await readRuntimeStartupSettings(previous)).autostart,false);
    assert.deepEqual(await readFile(source),original);
    const stateRoot=join(native,'.service-lasso/native-state');
    const state=JSON.parse(await readFile(join(stateRoot,'accepted.json'),'utf8'));
    state.documents['startup-rehearsal-backup'].original='changed';
    for(const file of ['accepted.json','state.json'])await writeFile(join(stateRoot,file),JSON.stringify(state));
    call('export',exportArgs,/backup conflict/);
    assert.deepEqual(await readFile(source),original);
  });
  assert.equal((await readRuntimeStartupSettings(legacy)).autostart,true);
  done=true;
}finally{
  if(done)await rm(root,{recursive:true,force:true});
  else console.error('Retained unsuccessful startup proof',root);
}
console.log(JSON.stringify({ok:true,enabledLaunch:true,disabledReopen:true,interruptedExport:true,previousReader:true}));
