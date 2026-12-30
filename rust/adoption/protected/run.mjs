import {challengeHistory} from "./continuity.mjs";
import {checkClaims} from './claims.mjs';
// No source-workspace argument: generates every protected fixture itself.
import {exerciseReturn} from './operator-replay.mjs';
import assert from 'node:assert/strict';
import {spawn,spawnSync} from 'node:child_process';
import {createHash,randomBytes} from 'node:crypto';
import {once} from 'node:events';
import {mkdtemp,readFile,writeFile,readdir,chmod,rm,symlink} from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import {createInterface} from 'node:readline';
import {pathToFileURL} from 'node:url';
import {generate} from './reference-generation.mjs';
import {verifySnapshot} from "./snapshot.mjs";
assert.equal(process.platform,'linux','Linux focused protected preflight only');
assert.equal(process.arch,'x64','pinned reference peer is Linux x64');
const [bin,peer,...flags]=process.argv.slice(2);
assert.ok(path.isAbsolute(bin??'')&&path.isAbsolute(peer??''),'absolute native binary directory and exact reference peer required');
assert.ok(flags.every(flag=>flag==='--focused')&&flags.length<=1,'unknown protected rehearsal option');
const focused=flags.includes('--focused');
const build=path.resolve(process.env.LASSO_REFERENCE_BUILD_ROOT??'dist');
const root=await mkdtemp(path.join(os.tmpdir(),'lasso-protected-'));
const companion=path.join(bin,'lasso-protected-handover-rehearsal');
const digest=bytes=>createHash('sha256').update(bytes).digest('hex');
const report={schemaVersion:'service-lasso.protected-handover-evidence.v1',host:process.platform,arch:process.arch,focused,qualification:false,checks:[],binaries:{},referenceModules:{},remainingGroups:['native protected reference workspace adoption/enrollment','native local auth and revocation translation','native active/completed receipt and replay translation','protected restoration and interrupted restore recovery','Windows protected handover execution']};
let generated,success=false;
async function bounded(promise,milliseconds,message){let timer;try{return await Promise.race([promise,new Promise((_,reject)=>{timer=setTimeout(()=>reject(new Error(message)),milliseconds);})]);}finally{clearTimeout(timer);}}
function native(command='preflight',status=0,input){
  const r=spawnSync(companion,[root,command],{input,env:{PATH:''},encoding:'utf8',timeout:10000,maxBuffer:1048576});
  assert.equal(r.error,undefined);
  for(const value of generated?.secrets??[])assert.ok(!(r.stdout+r.stderr).includes(value),'raw generated credential in native projection');
  assert.equal(r.status,status,r.stderr);
  return status===0?JSON.parse(r.stdout):r;
}
async function files(relative){
  const result=[];
  for(const entry of await readdir(path.join(root,relative),{withFileTypes:true})){
    assert.ok(!entry.isSymbolicLink(),'redirected generated inventory');
    const member=relative+'/'+entry.name;
    if(entry.isDirectory())result.push(...await files(member));
    else if(!entry.name.endsWith('.lock'))result.push(member);
  }
  return result;
}
try{
  for(const name of ['lasso-protected-handover-rehearsal','lasso-gateway','lasso-api','lasso-process-custodian','lasso-process-fixture'])report.binaries[name]=digest(await readFile(path.join(bin,name)));
  report.binaries.referenceBroker=digest(await readFile(peer));
  report.referenceNode={version:process.version,sha256:digest(await readFile(process.execPath))};
  for(const module of ['runtime/security/private-json.js','runtime/broker/runtime.js','runtime/broker/ipc-transport.js','runtime/auth/local-auth-store.js','runtime/operator/mcp-operations.js','runtime/operator/mcp-guarded-actions.js','runtime/recovery/history.js','runtime/audit/store.js','server/index.js'])report.referenceModules[module]=digest(await readFile(path.join(build,module)));

  // This digest is the binary extracted from the separately verified exact release archive.
  assert.equal(report.binaries.referenceBroker,'555c23a6f0925e34351e797f414c3a58db67aaa889a4c7462de8b000dcd2bf9a');
  await writeFile(path.join(root,'REHEARSAL'),'protected-generated-only-v1\n',{mode:0o600,flag:'wx'});
  generated=await generate(root,bin,peer,build);report.checks.push(...generated.checks);
  const selected=[...await files('workspace/.service-lasso/secretsbroker'),...await files('workspace/.service-lasso/mcp'),...await files('workspace/.service-lasso/audit/runtime'),...await files('services/protected-demo/.state/audit'),
    'workspace/.service-lasso/local-operator-auth.json','services/protected-demo/.state/recovery.json','services/protected-demo/.state/action-runs.json','services/protected-demo/data/effects'].sort();
  assert.equal(new Set(selected).size,selected.length);
  const members={};for(const member of selected){
    // Tighten only generated fixture objects after all reference writers stopped.
    for(let dir=path.dirname(path.join(root,member));dir!==root;dir=path.dirname(dir)){assert.ok(dir.startsWith(root+path.sep));await chmod(dir,0o700);}
    await chmod(path.join(root,member),0o600);members[member]=digest(await readFile(path.join(root,member)));
  }
  await writeFile(path.join(root,'INVENTORY.json'),JSON.stringify({version:1,members}),{mode:0o600,flag:'wx'});
  report.preflight=native();report.checks.push('closed protected schemas and original byte hashes, read-only native preflight');
  const inventory=path.join(root,'INVENTORY.json'),inventoryBytes=await readFile(inventory);
  const {readAuditEvents}=await import(pathToFileURL(path.join(build,'runtime/audit/store.js')).href);
  for(const [prefix,input] of [
    ['workspace/.service-lasso/audit/runtime/',{workspaceRoot:path.join(root,'workspace')}],
    ['services/protected-demo/.state/audit/',{serviceRoots:[path.join(root,'services/protected-demo')]}],
  ]){
    const member=selected.find(name=>name.startsWith(prefix)&&name.endsWith('.jsonl'));
    assert.ok(member);
    const filename=path.join(root,member), original=await readFile(filename);
    const lines=original.toString('utf8').split('\n');
    lines[0]=JSON.stringify({...JSON.parse(lines[0]),summary:'Changed generated audit record'});
    const changed=Buffer.from(lines.join('\n'));
    assert.equal((await readAuditEvents(input)).chainStatus,'verified');
    try{
      await writeFile(filename,changed);
      await writeFile(inventory,JSON.stringify({version:1,members:{...members,[member]:digest(changed)}}));
      assert.equal((await readAuditEvents(input)).chainStatus,'broken');
      native('preflight',1);
    }finally{
      await writeFile(filename,original);
      await writeFile(inventory,inventoryBytes);
    }
    assert.equal((await readAuditEvents(input)).chainStatus,'verified');
    native();
  }
  report.checks.push('prior and native readers reject re-inventoried runtime and service audit mutations');
  async function denyHistoryReturn(){
    native('preflight',1);
    native('snapshot',1);
    assert.ok(!(await readdir(root)).includes('return-protected'));
  }
  await challengeHistory({root,members,digest,native,readAuditEvents,refuse:denyHistoryReturn});
  report.checks.push('twelve inconsistent histories and an otherwise verified truncated operation chain refuse');
  try{
    for(const member of selected){const truncated={...members};delete truncated[member];await writeFile(inventory,JSON.stringify({version:1,members:truncated}));native('preflight',1);}
  }finally{await writeFile(inventory,inventoryBytes);}
  async function denyProfileReturn(){
    native('preflight',1);
    native('snapshot',1);
    assert.ok(!(await readdir(root)).includes('return-protected'));
  }
  const profileMember='workspace/.service-lasso/local-operator-auth.json';
  const profileFile=path.join(root,profileMember), originalProfile=await readFile(profileFile);
  const previous=JSON.parse(originalProfile);
  try{
    for(const changes of [
      {version:2},{credentialsAcknowledged:false},{forceSso:'false'},{seededAt:'2026-02-29T00:00:00.000Z'},
      {passwordHash:'!'.repeat(43)},{tokenHash:'x'.repeat(44)},{tokenSalt:previous.passwordSalt},
      {passwordSalt:'AAAAAAAAAAAAAAAAAAAAAB'},{unexpected:true},
    ]){
      const bytes=Buffer.from(JSON.stringify({...previous,...changes}));
      await writeFile(profileFile,bytes);
      await writeFile(inventory,JSON.stringify({version:1,members:{...members,[profileMember]:digest(bytes)}}));
      await denyProfileReturn();
    }
  }finally{
    await writeFile(profileFile,originalProfile);
    await writeFile(inventory,inventoryBytes);
  }
  for(const sibling of ['local-operator-auth.pending','local-operator-first-run.json']){
    const filename=path.join(path.dirname(profileFile),sibling);
    for(const redirect of [false,true]){
      if(redirect)await symlink('missing-generated-profile',filename);
      else await writeFile(filename,'{}',{flag:'wx',mode:0o600});
      try{await denyProfileReturn();}finally{await rm(filename);}
    }
  }
  native();
  report.checks.push('canonical acknowledged profile, nine changed projections and four unsettled siblings');
  native();report.checks.push('every required protected member omission refuses, including effects and both receipt/history families');

  const holder=spawn(companion,[root,'hold'],{env:{PATH:''},stdio:['ignore','pipe','ignore']});
  const heldExit=once(holder,'exit'),lines=createInterface({input:holder.stdout});
  try{
    assert.equal((await once(lines,'line',{signal:AbortSignal.timeout(10000)}))[0],'HELD');
    const denied=native('preflight',1);assert.match(denied.stderr,/native lease held/);
  }finally{holder.kill('SIGKILL');try{const [,signal]=await bounded(heldExit,6000,'native lease holder teardown unconfirmed');assert.equal(signal,'SIGKILL');}finally{lines.close();}}
  native();report.checks.push('native OS lease contention and reopen after abrupt owner death');
  const lockModule=pathToFileURL(path.join(build,'runtime/security/cross-process-file-lock.js')).href;
  const {withCrossProcessFileLock}=await import(lockModule);
  const lock=path.join(generated.workspace,'.service-lasso/mcp/operations.json.lock');
  native('restore-operator',1);
  native('snapshot',1); // No reference writer exclusion.
  let recheckClaims;
  await withCrossProcessFileLock(lock,async()=>{
    recheckClaims=await checkClaims({root,native,members,digest});
    report.checks.push('native replay binds unique claims and receipts, denies conflicts and never dispatches');
    const contender=spawnSync(process.execPath,['--input-type=module','-e',`import {withCrossProcessFileLock} from ${JSON.stringify(lockModule)}; await withCrossProcessFileLock(${JSON.stringify(lock)},async()=>{}, {timeoutMs:100});`],{cwd:root,env:{PATH:'',HOME:path.join(root,'home')},encoding:'utf8',timeout:3000,maxBuffer:65536});
    assert.equal(contender.status,1);assert.match(contender.stderr,/protected file lock is unavailable/);
    const source=await verifySnapshot({root,companion,native,generated,members,build,digest});
    report.checks.push('interrupted native operator return, exclusive publication and Broker exclusion');
    report.checks.push("interrupted member prefix and staged publication restart, exact protected readback, revocation and ledger continuity");
    await assert.rejects(exerciseReturn({root,source:root,members,digest,generated,build}),/verified return required/);
    await exerciseReturn({root,source,members,digest,generated,build});
    report.checks.push('verified return operator restart, once-only terminal replay, fresh dispatch and expired claim settlement');
  });report.checks.push('actual reference cross-process ledger lock contention');
  recheckClaims();
  const credential=path.join(generated.workspace,'.service-lasso/secretsbroker/runtime-credentials.json');
  const original=await readFile(credential);
  try{
    await writeFile(credential,'{"version":999}',{mode:0o600});native('preflight',1);
    await writeFile(credential,original);await chmod(credential,0o644);native('preflight',1);
    await chmod(credential,0o600);await rm(credential);await symlink(path.join(root,'REHEARSAL'),credential);native('preflight',1);
  }finally{await rm(credential,{force:true});await writeFile(credential,original,{mode:0o600,flag:'wx'});original.fill(0);}
  native();report.checks.push('changed, foreign-readable and redirected protected inputs refuse without adoption');
  const admission=spawnSync(path.join(bin,'lasso-gateway'),[generated.workspace,generated.services,path.join(bin,'lasso-process-custodian'),path.join(bin,'lasso-api')],{cwd:root,env:{PATH:'',SERVICE_LASSO_API_TOKEN:randomBytes(32).toString('hex'),LASSO_OBSERVER_TOKEN:randomBytes(32).toString('hex')},input:'',encoding:'utf8',timeout:10000,maxBuffer:1048576});
  assert.equal(admission.error,undefined);for(const value of generated.secrets)assert.ok(!(admission.stdout+admission.stderr).includes(value),'raw generated credential in admission refusal');assert.notEqual(admission.status,0);assert.ok(!admission.stdout.includes('"event":"ready"'));
  report.checks.push('ordinary native gateway refuses unadmitted protected reference state');
  for(const member of selected)assert.equal(digest(await readFile(path.join(root,member))),members[member]);
  assert.equal(await readFile(path.join(generated.serviceRoot,'data/effects'),'utf8'),'x');
  report.checks.push('all selected protected originals and once-only effect remain unchanged');
  for(const [module,expected] of Object.entries(report.referenceModules))assert.equal(digest(await readFile(path.join(build,module))),expected,'reference module changed during proof');
  for(const name of ['lasso-protected-handover-rehearsal','lasso-gateway','lasso-api','lasso-process-custodian','lasso-process-fixture'])assert.equal(digest(await readFile(path.join(bin,name))),report.binaries[name],'native binary changed during proof');
  const receipt=JSON.stringify(report);
  for(const value of generated.secrets)assert.ok(!receipt.includes(value),'raw generated secret in evidence');
  process.stdout.write(receipt+'\n');
  if(!focused){process.exitCode=1;process.stderr.write('Full protected handover remains unqualified; retained generated root '+root+'\n');}
  else success=true;
}finally{
  if(success)await rm(root,{recursive:true,force:true});
  else if(process.exitCode!==1)process.stderr.write('Retained failed protected fixture '+root+'\n');
}
