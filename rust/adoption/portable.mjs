// Linux qualification driver. Only caller-selected build tools and private test roots.
import assert from 'node:assert/strict';
import {createHash,randomBytes} from 'node:crypto';
import {execFileSync,spawn} from 'node:child_process';
import {once} from 'node:events';
import {constants} from 'node:fs';
import {lstat,mkdir,mkdtemp,open,readFile,readdir,rename,rm,symlink,writeFile} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {join,resolve} from 'node:path';
import {createInterface} from 'node:readline';
import {setTimeout as sleep} from 'node:timers/promises';
import {fileURLToPath} from 'node:url';

assert.equal(process.platform,'linux');
const bin=resolve(process.argv[2]);
const root=await mkdtemp(join(tmpdir(),'lasso-portability-'));
const legacy=join(root,'legacy'), native=join(root,'native'), services=join(root,'catalog');
const home=join(services,'counter'), data=join(home,'data'), backup=join(root,'backup');
const program=join(root,'counter');
process.env.SERVICE_LASSO_INSTANCE_REGISTRY_PATH=join(root,'instances.json');
process.env.SERVICE_LASSO_HOST_PORT_REGISTRY_PATH=join(root,'ports.json');
const {startApiServer}=await import('../../dist/server/index.js');
const {withWorkspaceLifecycleLock}=await import('../../dist/runtime/process/registry.js');
const hash=v=>createHash('sha256').update(v).digest('hex');
const token=()=>randomBytes(32).toString('hex');
const record=n=>'v1:'+n+'\n';

async function read(dir){
  // The only supported schema is one private, non-linked counter record.
  const rel=dir.slice(root.length+1);
  assert.equal(join(root,rel),dir);
  let parent=root;
  for(const part of rel.split('/')){
    assert.ok(part && part!=='.' && part!=='..');
    parent=join(parent,part);
    assert.ok((await lstat(parent)).isDirectory(),'redirected directory');
  }
  assert.deepEqual(await readdir(dir),['counter']);
  const path=join(dir,'counter');
  assert.ok((await lstat(path)).isFile(),'invalid member');
  const file=await open(path,constants.O_RDONLY|constants.O_NOFOLLOW);
  try{
    const meta=await file.stat();
    assert.ok(meta.isFile() && meta.nlink===1 && meta.size<=32);
    const bytes=await file.readFile();
    assert.match(bytes.toString(),/^v1:(0|[1-9][0-9]{0,8})\n$/);
    assert.equal(bytes.toString(),record(Number(bytes.toString().slice(3))));
    return bytes.toString();
  }finally{await file.close();}
}
async function restore(from,to,before){
  const current=await read(from);
  assert.equal(await read(to),before,'divergent original');
  assert.equal(current,record(2),'unmapped write');
  const stage=join(to,'pending');
  const file=await open(stage,'wx',0o600);
  try{await file.writeFile(current);await file.sync();}finally{await file.close();}
  await rename(stage,join(to,'counter'));
  const dir=await open(to,'r');
  try{await dir.sync();}finally{await dir.close();}
  assert.equal(await read(to),current);
}
async function changed(dir,n){
  for(let i=0;i<100;i++){
    if(await readFile(join(dir,'counter'),'utf8')===record(n))return;
    await sleep(50);
  }
  assert.fail('counter did not advance');
}
async function action(api,verb,key){
  const headers={'content-type':'application/json'};
  if(key)headers['x-service-lasso-admin-token']=key;
  const response=await fetch(api+'/api/services/counter/'+verb,{method:'POST',headers,body:'{"confirm":true}',redirect:'error',signal:AbortSignal.timeout(20000)});
  const result=await response.json();
  assert.equal(response.status,200,verb+' '+JSON.stringify(result).slice(0,500));
  return result;
}
async function reference(n){
  const api=await startApiServer({workspaceRoot:legacy,servicesRoot:services,port:0,version:'0.1.0'});
  try{
    if(n===1)for(const verb of ['install','config'])await action(api.url,verb);
    await action(api.url,'start');
    try{await changed(data,n);}finally{await action(api.url,'stop');}
  }finally{await api.stop();}
  assert.equal(await read(data),record(n));
}
async function gateway(run){
  const key=token();
  const child=spawn(join(bin,'lasso-gateway'),[native,services,join(bin,'lasso-process-custodian'),join(bin,'lasso-api')],{
    env:{PATH:'',SERVICE_LASSO_API_TOKEN:key,LASSO_OBSERVER_TOKEN:token()},stdio:['pipe','pipe','inherit']});
  const exit=once(child,'exit');child.stdin.on('error',()=>{});
  try{
    const lines=createInterface({input:child.stdout});
    const [line]=await once(lines,'line',{signal:AbortSignal.timeout(10000)});
    const {api,event}=JSON.parse(line);
    assert.equal(event,'ready');assert.match(api,/^http:\/\/127\.0\.0\.1:\d+$/);
    if(!run){
      const {state}=await action(api,'config',key);
      assert.equal(state.configured,true);
      assert.equal(state.running,false);
    }else{
      await action(api,'start',key);
      try{await changed(run,2);}finally{await action(api,'stop',key);}
    }
  }finally{
    child.stdin.end();
    const timer=setTimeout(()=>child.kill('SIGKILL'),10000);
    try{const [code]=await exit;assert.equal(code,0);}finally{clearTimeout(timer);}
  }
}
let ok=false;
try{
  for(const dir of [legacy,native,data,backup])await mkdir(dir,{recursive:true,mode:0o700});
  execFileSync('rustc',['--edition=2021',fileURLToPath(new URL('./counter.rs',import.meta.url)),'-o',program],{timeout:30000});
  const manifest={id:'counter',name:'Counter',description:'Disposable counter',version:'1.0.0',executable:program,args:[],enabled:true};
  await writeFile(join(home,'service.json'),JSON.stringify(manifest));
  await writeFile(join(data,'counter'),record(0),{flag:'wx'});
  const binaries={};
  for(const name of ['lasso-gateway','lasso-api','lasso-process-custodian']){
    binaries[name]=hash(await readFile(join(bin,name)));
  }
  await reference(1);
  await withWorkspaceLifecycleLock(legacy,async()=>{
    const original=await read(data);
    await writeFile(join(backup,'counter'),original,{flag:'wx',mode:0o400});
    assert.equal(await read(backup),original);
    await gateway();
    const digest=hash(JSON.stringify({counter:manifest}));
    const next=join(native,'.service-lasso/native-state/services/run/counter',digest,'data');
    assert.ok((await lstat(next)).isDirectory());
    assert.deepEqual(await readdir(next),[]);
    await writeFile(join(next,'counter'),original,{flag:'wx'});
    await gateway(next);
    assert.equal(await read(next),record(2));
    const invalid=join(root,'invalid');await mkdir(invalid);
    const bad=join(invalid,'counter');
    await symlink(join(backup,'counter'),bad);
    await assert.rejects(restore(invalid,data,original),/invalid member/);await rm(bad);
    await writeFile(bad,'v2:2\n');
    await assert.rejects(restore(invalid,data,original),assert.AssertionError);
    await writeFile(bad,record(2));await writeFile(join(invalid,'extra'),'unmapped');
    await assert.rejects(restore(invalid,data,original),assert.AssertionError);
    await assert.rejects(restore(next,data,record(0)),/divergent original/);
    assert.equal(await read(data),original);
    await restore(next,data,original);
    assert.equal(await read(backup),original);
  });
  await reference(3);
  assert.equal(await read(backup),record(1));
  console.log(JSON.stringify({host:process.platform,legacy:1,native:2,returned:3,backup:1,denials:4,binaries,serviceSha256:hash(await readFile(program))}));
  ok=true;
}finally{
  if(ok)await rm(root,{recursive:true,force:true});
  else console.error('Preserved data rehearsal',root);
}
