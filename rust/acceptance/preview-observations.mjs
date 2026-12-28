// Generated source differential only. No installed command or live authority.
import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {mkdtemp,mkdir,writeFile,readFile,chmod,readdir,lstat,rm,unlink,link,symlink,open,readlink} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {resolve,join} from 'node:path';
import {spawnSync} from 'node:child_process';
assert.equal(process.platform,'linux');
assert.equal(process.argv.length,4);
const [native,cli]=process.argv.slice(2).map(p=>resolve(p));
const hash=x=>createHash('sha256').update(x).digest('hex');
const pins={native:hash(await readFile(native)),cli:hash(await readFile(cli))};
const root=await mkdtemp(join(tmpdir(),'preview-observations-'));
await chmod(root,0o700);
let complete=false,compared=0,refused=0;
async function snapshot(path){const rows=[];for(const name of (await readdir(path)).sort()){const p=join(path,name),m=await lstat(p);rows.push([name,m.dev,m.ino,m.mode,m.nlink,m.size,m.mtimeMs,m.ctimeMs,m.isSymbolicLink()?await readlink(p):m.isDirectory()?await snapshot(p):m.isFile()?hash(await readFile(p)):"special"]);}return rows;}
try {
 for(const [i,command] of [null,'',' ','private-command-never-output'].entries()) {
  const cwd=join(root,String(i));await mkdir(cwd,{mode:0o700});
  const catalog=join(cwd,'catalog'),service=join(catalog,'demo');
  await mkdir(join(service,'.state'),{recursive:true,mode:0o700});await mkdir(join(service,'logs/runtime'),{recursive:true,mode:0o700});
  // mkdir recursive can retain an umask-dependent existing intermediate mode.
  for(const p of [catalog,service,join(service,'logs')])await chmod(p,0o700);
  const manifest={id:'demo',name:'Generated',description:'Generated fixture',executable:'unused',...(i%2?{broker:{}}:{})};
  const logs=[' \r\n\ufeff\n','alpha\n\u0085\n\n','last\nline\r\n'];
  for(const [name,text]of ['service','stdout','stderr'].map((name,j)=>[name,logs[j]]))await writeFile(join(service,'logs/runtime',name+'.log'),text,{mode:0o600});
  for(const [p,value]of [[join(cwd,'expected.json'),manifest],[join(service,'service.json'),manifest],[join(service,'.state/runtime.json'),{schemaVersion:'service-lasso.runtime-state.v1',running:false,lastAction:'stop',command}]])await writeFile(p,JSON.stringify(value),{mode:0o600});
  await writeFile(join(cwd,'generated-preview.fixture'),'generated-preview-observations-v1\n',{mode:0o600});
  const reference=spawnSync(process.execPath,[cli,'diagnostics','bundle','demo','--preview','--json','--services-root',catalog,'--workspace-root',join(cwd,'workspace')],{cwd,env:{PATH:'',HOME:cwd,USERPROFILE:cwd},encoding:'utf8',timeout:30000,maxBuffer:1048576});
  assert.ifError(reference.error);assert.equal(reference.status,0,reference.stderr);
  assert(!reference.stdout.includes('private-command-never-output')&&!reference.stderr.includes('private-command-never-output'));
  const servicePreview=JSON.parse(reference.stdout).services.find(s=>s.serviceId==='demo');assert(servicePreview);
  const expected={brokerPresent:servicePreview.redactions.find(r=>r.surface==='manifest.broker').redacted,commandRedacted:servicePreview.redactions.find(r=>r.surface==='lifecycle.runtime.command').redacted,totals:servicePreview.logSegments.map(s=>s.totalLines),generatedOnly:true,productionSourceActivated:false,qualified:false};
  const before=await snapshot(cwd);
  const observed=spawnSync(native,['--exact','preview_observations::generated_source_for_external_reference','--ignored','--nocapture'],{cwd,env:{PATH:'',HOME:cwd,USERPROFILE:cwd},encoding:'utf8',timeout:15000,maxBuffer:65536});
  assert.ifError(observed.error);assert.equal(observed.status,0,observed.stderr);
  assert(!observed.stdout.includes('private-command-never-output')&&!observed.stderr.includes('private-command-never-output'));
  assert(!observed.stdout.includes('GENERATED_PREVIEW_REFUSAL='));
  const lines=observed.stdout.split('\n').filter(x=>x.startsWith('GENERATED_PREVIEW_OBSERVATION='));assert.equal(lines.length,1);
  assert.deepEqual(JSON.parse(lines[0].split('=').slice(1).join('=')),expected);
  assert.deepEqual(await snapshot(cwd),before);compared++;
  if(i===3){
   const runtime=join(service,'.state/runtime.json'),stream=join(service,'logs/runtime/stdout.log');
   const original=await readFile(runtime),streamBytes=await readFile(stream);
   async function refuse(setup,restore,expectedReason='corrupt'){
    await setup();const before=await snapshot(cwd);
    const r=spawnSync(native,['--exact','preview_observations::generated_source_for_external_reference','--ignored','--nocapture'],{cwd,env:{PATH:'',HOME:cwd,USERPROFILE:cwd},encoding:'utf8',timeout:15000,maxBuffer:65536});
    assert.ifError(r.error);assert.equal(r.signal,null);assert.equal(r.status,0,r.stderr);assert(!r.stdout.includes('GENERATED_PREVIEW_OBSERVATION='));
    assert.deepEqual(r.stdout.split('\n').filter(x=>x.startsWith('GENERATED_PREVIEW_REFUSAL=')),['GENERATED_PREVIEW_REFUSAL='+expectedReason]);
    assert(r.stdout.includes('test result: ok. 1 passed; 0 failed;'));
    assert(!r.stdout.includes('private-command-never-output')&&!r.stderr.includes('private-command-never-output'));
    assert.deepEqual(await snapshot(cwd),before);await restore();refused++;
   }
   const put=(p,v)=>writeFile(p,v,{mode:0o600});
   await refuse(()=>unlink(runtime),()=>put(runtime,original),'missing');
   for(const v of [null,{}, {schemaVersion:'other',running:false,lastAction:'stop',command:null},
     {schemaVersion:'service-lasso.runtime-state.v1',command:'private-command-never-output'},
     {schemaVersion:'service-lasso.runtime-state.v1',running:true,lastAction:'stop',command:null},
     {schemaVersion:'service-lasso.runtime-state.v1',running:false,lastAction:'unsupported',command:null},
     {schemaVersion:'service-lasso.runtime-state.v1',running:false,lastAction:'stop',command:4},
     {schemaVersion:'service-lasso.runtime-state.v1',running:false,lastAction:'stop'}])
    await refuse(()=>put(runtime,JSON.stringify(v)),()=>put(runtime,original));
   await refuse(()=>put(runtime+'.pending','private pending'),()=>unlink(runtime+'.pending'));
   await refuse(()=>unlink(stream),()=>put(stream,streamBytes),'missing');
   await refuse(()=>chmod(stream,0o666),()=>chmod(stream,0o600),'owner');
   await refuse(()=>link(stream,stream+'.alias'),()=>unlink(stream+'.alias'),'unsafe-path');
   await refuse(async()=>{await unlink(stream);await symlink('service.log',stream);},async()=>{await unlink(stream);await put(stream,streamBytes);},'unsafe-path');
   await refuse(async()=>{await unlink(stream);const r=spawnSync('/usr/bin/mkfifo',['-m','600',stream]);assert.equal(r.status,0);},async()=>{await unlink(stream);await put(stream,streamBytes);},'unsafe-path');
   await refuse(async()=>{const f=await open(runtime,'r+');try{await f.truncate(128*1024+1);}finally{await f.close();}},()=>put(runtime,original),'oversized');
   await refuse(()=>put(join(service,'service.json'),'{}'),()=>put(join(service,'service.json'),JSON.stringify(manifest)));
  }
 }
 assert.equal(hash(await readFile(native)),pins.native);assert.equal(hash(await readFile(cli)),pins.cli);
 console.log(JSON.stringify({classification:'generated-linux-preview-observations',compared,refused,pins,host:{platform:process.platform,arch:process.arch},nativeSourceUnchanged:true,productionSourceActivated:false,installedRouting:false,qualified:false}));complete=true;
} finally {if(complete)await rm(root,{recursive:true});else console.error('Retained generated observation fixture',root);}
