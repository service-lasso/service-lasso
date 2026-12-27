// External test controller; accepts trusted binaries, never a source workspace.
import {fixture} from '../../acceptance/http-fixtures.mjs';
import assert from 'node:assert/strict';
import {realpath,mkdtemp,mkdir,writeFile,readFile,rm,chmod,symlink,link,unlink,rename} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {join,resolve,isAbsolute} from 'node:path';
import {spawn,spawnSync} from 'node:child_process';
import {once} from 'node:events';
import {createHash,randomBytes} from 'node:crypto';
import {createInterface} from 'node:readline';
import {fileURLToPath} from 'node:url';

const windows=process.platform==='win32';
assert.ok(windows||process.platform==='linux','unsupported rehearsal host');
assert.ok(process.argv[2] && isAbsolute(process.argv[2]),'absolute trusted binary directory required');
const bin=resolve(process.argv[2]);
const exe=name=>join(bin,name+(windows?'.exe':''));
const baseEnv=windows?{PATH:'',SystemRoot:process.env.SystemRoot}:{PATH:''};
const sealed=process.argv[4]==='--sealed';
const firstCycle=['start','stop'];
const afterReopen=['start','restart','stop'];
if(sealed)for(let cycle=0;cycle<63;cycle++)afterReopen.push('start','stop');
const expectedActions=[...firstCycle,...afterReopen];
const scenario=process.argv[3]??'supported';
assert.ok(['supported','refusal-only'].includes(scenario),'unknown rehearsal scenario');
for(const key of Object.keys(process.env)){
  if(key.startsWith('SERVICE_LASSO_') || key.startsWith('LASSO_'))delete process.env[key];
}
// Expand Windows 8.3 aliases before creation. Never resolve the generated root itself.
const root=await mkdtemp(join(await realpath(tmpdir()),'lasso-migration-'));
if(windows){
  const shell=join(process.env.SystemRoot,'System32/WindowsPowerShell/v1.0/powershell.exe');
  const protect=spawnSync(shell,['-NoProfile','-NonInteractive','-Command',`
    $ErrorActionPreference='Stop'
    $sid=[System.Security.Principal.WindowsIdentity]::GetCurrent().User
    $acl=New-Object System.Security.AccessControl.DirectorySecurity
    $acl.SetOwner($sid)
    $acl.SetAccessRuleProtection($true,$false)
    $acl.AddAccessRule([System.Security.AccessControl.FileSystemAccessRule]::new($sid,'FullControl','ContainerInherit,ObjectInherit','None','Allow'))
    Set-Acl -LiteralPath $env:GENERATED_ROOT -AclObject $acl
    $check=Get-Acl -LiteralPath $env:GENERATED_ROOT
    if(!$check.AreAccessRulesProtected -or $check.Owner -ne $sid.Translate([System.Security.Principal.NTAccount]).Value -or $check.Access.Count -ne 1 -or $check.Access[0].IdentityReference.Translate([System.Security.Principal.SecurityIdentifier]).Value -ne $sid.Value){throw 'private root verification failed'}
  `],{env:{...process.env,GENERATED_ROOT:root},encoding:'utf8',timeout:15000});
  assert.equal(protect.status,0,protect.stderr);
}
const legacy=join(root,'legacy'),native=join(root,'native'),service=join(root,'service');
const home=join(root,'home');
await mkdir(home,{mode:0o700});
for(const key of ['HOME','USERPROFILE','APPDATA','LOCALAPPDATA','XDG_CONFIG_HOME','XDG_DATA_HOME','XDG_CACHE_HOME','XDG_STATE_HOME'])process.env[key]=home;
const file=join(service,'.state/meta.json');
process.env.SERVICE_LASSO_INSTANCE_REGISTRY_PATH=join(root,'instances.json');
process.env.SERVICE_LASSO_HOST_PORT_REGISTRY_PATH=join(root,'ports.json');
const {startApiServer}=await import('../../../dist/server/index.js');
const {withWorkspaceLifecycleLock,readProcessOwnershipRegistry}=await import('../../../dist/runtime/process/registry.js');
const {readRuntimeGenerationRegistry,readRuntimeInstanceState}=await import('../../../dist/runtime/instance/registry.js');
const {readStartupTransactionJournal}=await import('../../../dist/runtime/startup/transaction.js');
const {readRuntimeEndpointAllocationPlan}=await import('../../../dist/runtime/ports/allocation.js');
const {writeServiceMeta,readServiceMetaRevision,compareAndSwapServiceMeta}=await import('../../../dist/runtime/state/meta.js');
const {withCrossProcessFileLock}=await import('../../../dist/runtime/security/cross-process-file-lock.js');
const digest=b=>createHash('sha256').update(b).digest('hex');
const report={schemaVersion:'service-lasso.migration-evidence.v1',host:process.platform,arch:process.arch,scenario,
  supportedSchemas:['.state/meta.json: favorite:boolean, dependencyGraphPosition:null|{x,y} bounded integers',
    'five reference lifecycle envelopes: validated read-only archive, no PID adoption'],
  remainingCases:['service databases and arbitrary service data','secrets and operator ledgers',
    'translation of arbitrary native lifecycle writes','live handover and release'],checks:[],binaries:{}};
const binary=exe('lasso-migration-rehearsal');
const nativeEnv={...baseEnv,SERVICE_LASSO_API_TOKEN:randomBytes(32).toString('hex'),LASSO_OBSERVER_TOKEN:randomBytes(32).toString('hex')};
function run(command,expected=0,extra=[]){
  const p=spawnSync(binary,[root,command,...extra],{env:baseEnv,encoding:'utf8',timeout:15000,maxBuffer:1024*1024});
  assert.equal(p.error,undefined);assert.equal(p.status,expected,p.stderr);
  return expected===0?JSON.parse(p.stdout.trim().split('\n').at(-1)):p.stderr;
}
async function killAt(command,generation,phase){
  const child=spawn(binary,[root,command,String(generation),phase],{env:baseEnv,stdio:['ignore','pipe','pipe']});
  let stderr='';child.stderr.on('data',b=>stderr+=b);
  const lines=createInterface({input:child.stdout});
  const exit=once(child,'exit');
  try{
    const [line]=await once(lines,'line',{signal:AbortSignal.timeout(10000)});
    assert.equal(line,'PAUSED '+phase,stderr);
    assert.match(run('inspect',1),/workspace lease is already held/);
  }finally{
    child.kill('SIGKILL');
    await exit;lines.close();
  }
}
async function readers(){
  const processes=await readProcessOwnershipRegistry(legacy);
  const generations=await readRuntimeGenerationRegistry(legacy);
  const instance=await readRuntimeInstanceState({workspaceRoot:legacy});
  const startup=await readStartupTransactionJournal(legacy);
  const allocation=await readRuntimeEndpointAllocationPlan(legacy);
  assert.ok(processes.entries.length>0 && generations.generations.length>0);
  assert.ok(instance.instanceId && startup.transactionId && allocation.allocationId);
  return {processes,generations,instance,startup,allocation};
}
async function gateway(reopened=false){
  const child=spawn(exe('lasso-gateway'),[native,join(root,'catalog'),exe('lasso-process-custodian'),exe('lasso-api')],{
    cwd:native,env:nativeEnv,stdio:['pipe','pipe','pipe']});
  child.stdin.on('error',()=>{});
  let stderr='';child.stderr.on('data',b=>stderr+=b);
  const exit=once(child,'exit');
  const lines=createInterface({input:child.stdout});
  try{
    const [line]=await once(lines,'line',{signal:AbortSignal.timeout(10000)});
    const {api,event}=JSON.parse(line);assert.equal(event,'ready');assert.match(api,/^http:\/\/127\.0\.0\.1:\d+$/);
    const response=await fetch(api+'/api/services',{headers:{'x-service-lasso-admin-token':nativeEnv.SERVICE_LASSO_API_TOKEN},signal:AbortSignal.timeout(10000)});
    assert.equal(response.status,200);assert.deepEqual((await response.json()).services.map(v=>v.id),['migration-demo']);
    assert.match(run('inspect',1),/workspace lease is already held/);
    const id='migration-demo', after={favorite:false,dependencyGraphPosition:{x:19,y:-31}};
    const before={favorite:true,dependencyGraphPosition:{x:87,y:-19}};
    const {createServicesMetaResponse,createServiceMetaResponse}=await import('../../../dist/server/routes/service-meta.js');
    async function metaCall(method,token,status,body,key,origin=api){
      const url=origin+'/api/services/'+(method==='GET'?'meta':id.replaceAll('-', '%2D')+'/meta')+'?view=detail';
      const response=await fetch(url,{method,headers:{'content-type':'application/json',
        ...(token?{authorization:'Bearer '+token}:{}),...(key?{'idempotency-key':key}:{})},
        body:body&&JSON.stringify(body),signal:AbortSignal.timeout(8000)});
      const text=await response.text();
      assert.equal(response.status,status,method+' metadata result '+response.status);
      for(const secret of [root,nativeEnv.SERVICE_LASSO_API_TOKEN,'untrusted-actor','private-reason']) assert.ok(!text.includes(secret));
      return JSON.parse(text);
    }
    const observer=nativeEnv.LASSO_OBSERVER_TOKEN,admin=nativeEnv.SERVICE_LASSO_API_TOKEN;
    const patch={...after,actor:'untrusted-actor',reason:'private-reason'};
    if(!reopened) {
      // The reference can mutate only its own generated catalog. It never opens
      // either the accepted workspace or the return copy.
      const catalog=join(root,'reference-meta'),folder=join(catalog,id);
      const work=join(root,'reference-work');
      await mkdir(folder,{recursive:true,mode:0o700});
      await mkdir(work,{mode:0o700});
      await writeFile(join(folder,'service.json'),await readFile(join(root,'catalog',id,'service.json')));
      await writeServiceMeta(folder,before);
      const reference=fixture(process.execPath,[fileURLToPath(new URL('../../acceptance/http-reference.mjs',import.meta.url)),work,catalog],
        {...process.env,SERVICE_LASSO_WORKSPACE_ROOT:work,SERVICE_LASSO_LOCAL_ADMIN_TOKEN:admin,
          SERVICE_LASSO_INSTANCE_REGISTRY_PATH:join(work,'instances.json'),
          SERVICE_LASSO_HOST_PORT_REGISTRY_PATH:join(work,'ports.json')});
      try{
        const endpoint=await reference.ready;
        const read=()=>metaCall('GET',admin,200,undefined,undefined,endpoint);
        const initial=await read();
        assert.deepEqual(initial,await metaCall('GET',observer,200));
        await metaCall('PATCH',admin,400,{favorite:'yes'},undefined,endpoint);
        await metaCall('PATCH',admin,400,{dependencyGraphPosition:{x:1}},undefined,endpoint);
        assert.deepEqual(await read(),initial);
        const valid=await metaCall('PATCH',admin,200,patch,'metadata-replay',endpoint);
        assert.deepEqual(valid,createServiceMetaResponse(id,{id,...after}));
        assert.deepEqual(await read(),createServicesMetaResponse([{id,...after}]));
      }finally{assert.equal(await reference.close(),true);}
      assert.deepEqual((await readServiceMetaRevision(folder)).meta,after);
      report.checks.push('reference HTTP metadata patch and invalid fields compared against native API and persisted service state');
    }
    await metaCall('GET',null,401);
    assert.deepEqual(await metaCall('GET',observer,200),createServicesMetaResponse([{id,...(reopened?after:before)}]));
    await metaCall('PATCH',observer,403,patch);
    await metaCall('PATCH',admin,400,{favorite:'yes'});
    await metaCall('PATCH',admin,400,{dependencyGraphPosition:{x:1}});
    await metaCall('PATCH',admin,409,{favorite:true,expectedRevision:0});
    assert.deepEqual(await metaCall('PATCH',admin,200,patch,'metadata-replay'),createServiceMetaResponse(id,{id,...after}));
    await metaCall('PATCH',admin,409,{favorite:true},'metadata-replay');
    assert.deepEqual(await metaCall('GET',observer,200),{services:[{id,...after}]});
    // Exercise a second complete cycle after the native owner reopens.
    for(const verb of (reopened?afterReopen:firstCycle)){
      const response=await fetch(api+'/api/services/migration-demo/'+verb,{method:'POST',headers:{'x-service-lasso-admin-token':nativeEnv.SERVICE_LASSO_API_TOKEN,'content-type':'application/json'},body:'{"confirm":true}',signal:AbortSignal.timeout(10000)});
      assert.equal(response.status,200,await response.text());
      if(verb==='start')assert.match(run('export-runtime',1,['0']),/workspace lease is already held/);
    }
  }finally{
    child.stdin.end();const timer=setTimeout(()=>child.kill('SIGKILL'),10000);
    try{const [code]=await exit;assert.equal(code,0,stderr);}finally{clearTimeout(timer);lines.close();}
  }
}
let ok=false;
try{
  for(const dir of [legacy,native,join(service,'.state'),join(root,'catalog/migration-demo')])await mkdir(dir,{recursive:true,mode:0o700});
  await writeFile(join(root,'REHEARSAL'),'generated-only-v1\n',{mode:0o600,flag:'wx'});
  for(const name of ['lasso-migration-rehearsal','lasso-gateway','lasso-api','lasso-process-custodian','lasso-process-fixture'])report.binaries[name]=digest(await readFile(exe(name)));
  await writeFile(join(root,'catalog/migration-demo/service.json'),JSON.stringify({id:'migration-demo',name:'Migration demo',description:'Generated isolated fixture',enabled:true,executable:exe('lasso-process-fixture'),args:['capture']}));
  const api=await startApiServer({workspaceRoot:legacy,servicesRoot:join(root,'catalog'),port:0,version:'0.1.0'});
  try{assert.equal((await fetch(api.url+'/api/services')).status,200);}finally{await api.stop();}
  if(windows){
    // Elevated runners may give Node-created objects an Administrators owner.
    // Bind only the fixed generated fixture inventory, before acquiring leases.
    const owner=spawnSync(join(process.env.SystemRoot,'System32/WindowsPowerShell/v1.0/powershell.exe'),
      ['-NoProfile','-NonInteractive','-Command',`
        $ErrorActionPreference='Stop'
        $sid=[System.Security.Principal.WindowsIdentity]::GetCurrent().User
        foreach($name in @('native','legacy','legacy/.service-lasso','legacy/runtime',
          'legacy/.service-lasso/processes.json','legacy/.service-lasso/runtime-generations.json',
          'legacy/.service-lasso/runtime-instance.json','legacy/.service-lasso/startup-transaction.json',
          'legacy/runtime/endpoint-allocation.json')){
          $item=Get-Item -Force -LiteralPath (Join-Path $env:GENERATED_ROOT $name)
          if($item.Attributes -band [IO.FileAttributes]::ReparsePoint){throw 'unexpected fixture redirection'}
          $acl=$item.GetAccessControl()
          $acl.SetOwner($sid)
          $item.SetAccessControl($acl)
        }
      `],{env:{...process.env,GENERATED_ROOT:root},encoding:'utf8',timeout:15000});
    assert.equal(owner.status,0,owner.stderr);
  }
  const before=await readers();
  await writeServiceMeta(service,{favorite:false,dependencyGraphPosition:{x:-12,y:640}});
  const prior=await readServiceMetaRevision(service);
  await chmod(file,0o600);
  const original=await readFile(file);
  report.checks.push('actual reference server creates and stops production lifecycle state; five actual readers');
  await withWorkspaceLifecycleLock(legacy,()=>withCrossProcessFileLock(file+'.lock',async()=>{
    const lockModule=new URL('../../../dist/runtime/security/cross-process-file-lock.js',import.meta.url).href;
    const denied=spawnSync(process.execPath,['--input-type=module','-e',`import {withCrossProcessFileLock} from ${JSON.stringify(lockModule)}; await withCrossProcessFileLock(${JSON.stringify(file+'.lock')},async()=>{}, {timeoutMs:100});`],{encoding:'utf8',timeout:3000});
    assert.equal(denied.status,1);assert.match(denied.stderr,/protected file lock is unavailable/);
    // Refuse invalid production input before any archive is accepted.
    for(const bytes of ['{','{"favorite":false,"favorite":true,"dependencyGraphPosition":null}','{"version":999,"favorite":false,"dependencyGraphPosition":null}','{"favorite":false,"unknown":1}']){
      await writeFile(file,bytes);run('import',1);assert.equal(run('inspect').generation,0);
    }
    const instanceFile=join(legacy,'.service-lasso/runtime-instance.json');
    const instanceBytes=await readFile(instanceFile);
    const instance=JSON.parse(instanceBytes);
    for(const changed of [{...instance,version:999},{...instance,workspaceId:'slw_foreign'}]){
      await writeFile(instanceFile,JSON.stringify(changed));
      assert.match(run('import',1),/invalid runtime-instance/);
      assert.equal(run('inspect').generation,0);
    }
    await writeFile(instanceFile,instanceBytes);
    await rm(file);
    if(windows){
      await symlink(home,file,'junction');
      assert.match(run('import',1),/redirected member/);
      await unlink(file);
    }else{
      await symlink(join(root,'REHEARSAL'),file);
      assert.match(run('import',1),/redirected member/);
      await rm(file);
    }
    await link(join(root,'REHEARSAL'),file);
    assert.match(run('import',1),/linked member/);
    await rm(file);await writeFile(file,original,{mode:0o600});
    await killAt('import',0,'JournalSynced');
    assert.equal(run('inspect').generation,0);
    const imported=run('import');assert.equal(imported.generation,1);
    assert.equal(Object.keys(imported.documents['migration-backup'].envelopes).length,5);
    const backup=JSON.stringify(imported.documents['migration-backup']);
    assert.equal(run('import').generation,1,'resume import must be idempotent');
    assert.match(run('write',1,['0']),/stale generation/);
    run('write',0,['1']);
    for(const phase of ['CandidateSynced','JournalSynced','Published','Accepted','Cleaned']){
      const current=run('inspect');
      await killAt('write',current.generation,phase);
      const recovered=run('inspect');
      assert.ok([current.generation,current.generation+1].includes(recovered.generation));
      assert.deepEqual(recovered.documents['service-meta'],{favorite:true,dependencyGraphPosition:{x:87,y:-19}});
      assert.equal(JSON.stringify(recovered.documents['migration-backup']),backup);
    }
    await writeFile(file,'{"favorite":true,"dependencyGraphPosition":null}');
    assert.match(run('restore',1),/legacy metadata conflict/);
    await writeFile(file,original);
    await killAt('restore',0,'BeforeRestore');assert.deepEqual(await readFile(file),original);
    await killAt('restore',0,'RestoreStaged');assert.deepEqual(await readFile(file),original);
    await killAt('restore',0,'AfterRestore');
    run('restore');run('restore');
    assert.equal(JSON.stringify(run('inspect').documents['migration-backup']),backup);
    assert.deepEqual(await readers(),before,'reference lifecycle envelope originals changed');
    if(scenario==='refusal-only'){
    await gateway();
    await gateway(true);
    const accepted=run('inspect');
    if(sealed){
      assert.equal(expectedActions.length,131);
      const state=accepted.documents['lifecycle-v1'];
      assert.equal(state.audit.length,128);
      assert.equal(state.history.count,131);
      assert.equal(state.history.sealed.length,4);
      report.sealedHistory={actions:131,retained:128,segments:4};
    }
    const records=accepted.documents['service-metadata-v1'];
    assert.equal(records.changes.length,1);
    assert.equal(records.changes[0].actor,'native-owner');
    assert.ok(!JSON.stringify(records).includes('untrusted-actor')&&!JSON.stringify(records).includes('private-reason'));
    const previous=join(root,'previous-reader');
    await mkdir(join(previous,'.state'),{recursive:true,mode:0o700});
    run('export-meta');
    const {readStoredState}=await import('../../../dist/runtime/state/readState.js');
    const {parseLifecycleState}=await import('../../../dist/runtime/state/rehydrate.js');
    const output=join(previous,'.state/runtime.json');
    const revision=String(accepted.generation);
    assert.match(run('export-runtime',1,[String(accepted.generation-1)]),/stale history generation/);
    await assert.rejects(readFile(output),e=>e.code==='ENOENT');
    if(sealed){
      const first=accepted.documents['lifecycle-v1'].history.sealed[0];
      assert.match(first,/^[a-f0-9]{64}$/);
      const segment=join(native,'.service-lasso/native-state','audit-'+first+'.jsonl');
      const originalSegment=await readFile(segment);
      const retained=join(root,'retained-earliest-audit');
      await rename(segment,retained);
      try{
        run('export-runtime',1,[revision]);
        await assert.rejects(readFile(output),e=>e.code==='ENOENT');
        const altered=Buffer.from(originalSegment);
        altered[0]^=1;
        await writeFile(segment,altered,{flag:'wx',mode:0o600});
        run('export-runtime',1,[revision]);
        await assert.rejects(readFile(output),e=>e.code==='ENOENT');
        assert.deepEqual(await readFile(segment),altered);
        await unlink(segment);
      }finally{
        await assert.rejects(readFile(segment),e=>e.code==='ENOENT');
        await rename(retained,segment);
      }
      assert.deepEqual(await readFile(segment),originalSegment);
      report.sealedHistory.earliestSegmentRefusals=2;
    }
    const declaration=join(root,'catalog/migration-demo/service.json');
    const manifest=await readFile(declaration);
    try{
      await writeFile(declaration,JSON.stringify({...JSON.parse(manifest),name:'Changed service'}));
      assert.match(run('export-runtime',1,[revision]),/foreign catalog/);
    }finally{await writeFile(declaration,manifest);}
    await assert.rejects(readFile(output),e=>e.code==='ENOENT');
    const stage=join(previous,'.state/runtime.history-pending');
    const absent=()=>assert.rejects(readFile(output),e=>e.code==='ENOENT');
    const refused=()=>run('export-runtime',1,[revision]);
    await writeFile(stage,'{',{flag:'wx',mode:0o600});
    refused();await absent();assert.equal(await readFile(stage,'utf8'),'{');await unlink(stage);
    await killAt('export-runtime',revision,'HistoryStaged');
    await absent();assert.deepEqual(run('inspect'),accepted);
    const staged=await readFile(stage);
    const writer=spawn(binary,[root,'export-runtime',revision,'HistoryCheck'],
      {env:baseEnv,stdio:['pipe','pipe','pipe'],timeout:20000,killSignal:'SIGKILL'});
    const closed=once(writer,'close');
    const lines=createInterface({input:writer.stdout});
    let errors='';
    writer.stderr.on('data',data=>errors+=data);
    writer.stdin.on('error',()=>{});
    try{
      const [line]=await once(lines,'line',{signal:AbortSignal.timeout(10000)});
      assert.equal(line,'PAUSED HistoryCheck');
      await writeFile(declaration,JSON.stringify({...JSON.parse(manifest),name:'Drift during export'}));
      writer.stdin.end(Buffer.from([1]));
      const [status]=await closed;
      assert.equal(status,1,'changed source must prevent publication');
      assert.match(errors,/foreign catalog/);
      await absent();
      assert.deepEqual(await readFile(stage),staged);
    }finally{
      if(writer.exitCode===null&&writer.signalCode===null)writer.kill('SIGKILL');
      await closed;lines.close();
      await writeFile(declaration,manifest);
    }
    assert.deepEqual(run('inspect'),accepted);
    const changed=Buffer.from(staged);changed[0]^=1;
    await writeFile(stage,changed);refused();await absent();assert.deepEqual(await readFile(stage),changed);
    await writeFile(stage,staged);
    await link(stage,stage+'.link');refused();await absent();await unlink(stage+'.link');
    if(!windows){
      await chmod(stage,0o644);refused();await absent();await chmod(stage,0o600);
    }
    await writeFile(output,'occupied',{flag:'wx',mode:0o600});
    refused();assert.equal(await readFile(output,'utf8'),'occupied');
    assert.deepEqual(await readFile(stage),staged);await unlink(output);
    assert.deepEqual(run('export-runtime',0,[revision]),accepted);
    await assert.rejects(readFile(stage),e=>e.code==='ENOENT');
    assert.deepEqual(await readFile(output),staged);
    const bytes=await readFile(output);
    const stored=await readStoredState(previous);
    assert.deepEqual(stored.runtime,{schemaVersion:'service-lasso.runtime-state.v1',running:false,
      pid:null,generationId:null,lastAction:'stop',actionHistory:expectedActions});
    const old=parseLifecycleState({serviceRoot:previous,manifest:{id:'migration-demo'}},stored);
    assert.equal(old.running,false);assert.equal(old.runtime.pid,null);
    assert.equal(old.lastAction,'stop');assert.deepEqual(old.actionHistory,expectedActions);
    run('export-runtime',1,[revision]);
    assert.deepEqual(await readFile(output),bytes);
    assert.deepEqual(await readers(),before);
    assert.deepEqual(run('inspect'),accepted);
    report.checks.push('verified start-stop and start-restart-stop across native reopen read by previous lifecycle parser without owner adoption');
    const readback=await readServiceMetaRevision(previous);
    assert.deepEqual(readback.meta,{favorite:false,dependencyGraphPosition:{x:19,y:-31}});
    report.checks.push('native metadata authorization, patch, stale revision, key conflict, replay across restart and exported previous-reader copy');
    assert.ok(Object.keys(accepted.documents).length>2,'gateway must accept real lifecycle writes');
    assert.match(run('restore',1),/unmapped accepted native writes/);
    assert.deepEqual(run('inspect'),accepted,'failed rollback lost accepted writes');
      report.checks.push('independent generated-root gateway/API/custodian start/stop with empty PATH; rollback refuses unmapped writes and retains exact accepted snapshot; no subsequent old-owner mutation');
    }
    report.checks.push('reference lifecycle and metadata locks held; native lease excludes migration contenders',
      'invalid/duplicate/unknown metadata schema, future lifecycle version, foreign workspace identity and redirected metadata refused',
      'verified archive; idempotent import; stale generation refusal',
      'real process kill/reopen at all five native commit phases; accepted edits and backup retained',
      'conflicting legacy edit refused; restore before/staged/after interruption resumed idempotently');
  }));
  if(scenario==='supported'){
  const after=await readServiceMetaRevision(service);
  assert.deepEqual(after.meta,{favorite:true,dependencyGraphPosition:{x:87,y:-19}});
  await assert.rejects(compareAndSwapServiceMeta(service,prior.revision,{favorite:false}),/Metadata changed/);
  await compareAndSwapServiceMeta(service,after.revision,{favorite:false});
  assert.equal((await readServiceMetaRevision(service)).meta.favorite,false);
  report.checks.push('actual old-owner strict reader sees native edits; stale CAS refused; current CAS accepted');
    const independent=spawnSync(process.execPath,[fileURLToPath(import.meta.url),bin,'refusal-only'],{encoding:'utf8',timeout:120000,maxBuffer:2*1024*1024});
    assert.equal(independent.status,0,independent.stderr);
    report.unmappedTrial=JSON.parse(independent.stdout);
    assert.equal(report.unmappedTrial.scenario,'refusal-only');
  }
  console.log(JSON.stringify(report,null,2));ok=true;
}finally{
  if(ok)await rm(root,{recursive:true,force:true});
  else console.error('Preserved failed migration rehearsal',root);
}
