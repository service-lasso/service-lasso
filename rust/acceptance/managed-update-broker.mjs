// Actual generated Broker loss at managed durable boundaries; no production hook.
import assert from 'node:assert/strict';
import {spawn} from 'node:child_process';
import {tmpdir} from 'node:os';
import {once} from 'node:events';
import {readFile,writeFile,mkdir} from 'node:fs/promises';
import {join,isAbsolute,dirname} from 'node:path';
import {createHash} from 'node:crypto';
import {runSetupAcceptance} from './setup.mjs';
import {bounded} from './http-fixtures.mjs';
const bin=process.argv[2];assert.ok(isAbsolute(bin));const hash=v=>createHash('sha256').update(v).digest('hex');
const phases=['managed_stopped','managed_finalizing'];
for(const phase of phases){
 let catalog,root,checked=false;const privateValues=[];
 const result=await runSetupAcceptance(bin,{
  async onCatalog(input){
   ({catalog,root}=input);privateValues.push(root,catalog);await mkdir(join(catalog,'pinned'));
   const bytes=await readFile(join(bin,'lasso-process-fixture')),prior=hash('managed prior archive'),next=hash('managed next archive');
   const source={type:'github-release',repo:'fixture/catalog',tag:'v1'},platform={command:'tool',args:['sleep'],assetName:'fixture.zip',archiveType:'zip',sha256:prior};
   await writeFile(join(catalog,'pinned/service.json'),JSON.stringify({id:'pinned',name:'Pinned',version:'1',artifact:{kind:'archive',source,platforms:{default:platform}},updates:{mode:'install',track:'v2',candidate:{tag:'v2',sha256:next}}}));
   for(const [tag,sha256] of [['v1',prior],['v2',next]]){
    const selection={service_id:'pinned',version:'1',host:{platform:process.platform,arch:process.arch},platform_key:'default',repo:source.repo,tag,asset_name:'fixture.zip',archive_type:'zip',asset_url:null,sha256,checksum_asset:null,command:'tool',args:['sleep']};
    const active=join(root,'.service-lasso/native-state/services/artifacts',hash(JSON.stringify(selection))),payload=join(active,'payload'),command=join(payload,'tool');await mkdir(payload,{recursive:true,mode:0o700});await writeFile(command,bytes,{mode:0o600});await writeFile(join(active,'receipt.json'),JSON.stringify({selection,sha256,size:bytes.length,root:payload,command,args:['sleep'],reused:false,files:{tool:hash(bytes)}}));
   }
  },
  async onInitialized({api,admin}){
   privateValues.push(admin);const post=async(path,body)=>{const response=await fetch(api+path,{method:'POST',headers:{'x-service-lasso-admin-token':admin,'content-type':'application/json'},body:JSON.stringify(body),signal:AbortSignal.timeout(15000)});assert.equal(response.status,200,path);};
   await post('/api/services/pinned/install',{confirm:true});await post('/api/updates/check',{serviceId:'pinned'});await post('/api/services/pinned/update/download',{});
  },
  async onStopped(ctx){
   privateValues.push(ctx.brokerToken,ctx.brokerTarget);const control=join(dirname(root),'managed-control');await mkdir(control,{mode:0o700});
   const driverEnv={PATH:'',TMPDIR:tmpdir(),MANAGED_TEST_ROOT:root,MANAGED_TEST_CATALOG:catalog,MANAGED_TEST_CUSTODIAN:join(bin,'lasso-process-custodian'),MANAGED_TEST_PHASE:phase,MANAGED_TEST_CONTROL:control,MANAGED_TEST_BROKER_TARGET:ctx.brokerTarget,MANAGED_TEST_BROKER_TOKEN:ctx.brokerToken};
   const child=spawn(join(bin,'examples/managed-broker'),[],{env:driverEnv,stdio:['ignore','pipe','pipe']});
   let stdout='',stderr='',settled=false,offline=false;child.stdout.on('data',c=>{stdout+=c;assert.ok(stdout.length<=8192);});child.stderr.on('data',c=>{stderr+=c;assert.ok(stderr.length<=8192);});const done=once(child,'exit').then(v=>{settled=true;return v;});
   try{
    const deadline=Date.now()+15000;while(!(await readFile(join(control,'held')).then(()=>true,()=>false))){assert.ok(!settled&&Date.now()<deadline,'managed boundary not reached');await new Promise(r=>setTimeout(r,5));}
    await ctx.stopBroker();offline=true;await writeFile(join(control,'release'),'actual peer stopped');const [code,signal]=await bounded(done,15000);assert.equal(code,0,stderr);assert.equal(signal,null);
    for(const value of privateValues)assert.ok(!stdout.includes(value)&&!stderr.includes(value));
    assert.deepEqual(JSON.parse(stdout),{actualBrokerLost:true,boundary:phase,status:phase==='managed_stopped'?'failed':'succeeded',committedTerminal:true,cleanupSettled:true});checked=true;
   }finally{
    await writeFile(join(control,'release'),'cleanup');if(!settled){child.kill('SIGKILL');await bounded(done,5000);}if(offline)await ctx.startBroker();
   }
   const again=spawn(join(bin,'examples/managed-broker'),[],{env:{...driverEnv,MANAGED_TEST_REOPEN:'1'},stdio:['ignore','pipe','pipe']});let reopened='',reopenError='';again.stdout.on('data',c=>{reopened+=c;assert.ok(reopened.length<=8192);});again.stderr.on('data',c=>{reopenError+=c;assert.ok(reopenError.length<=8192);});
   let reopenSettled=false;const reopenDone=once(again,'exit').then(value=>{reopenSettled=true;return value;});
   try{const [code,signal]=await bounded(reopenDone,15000);assert.equal(code,0,reopenError);assert.equal(signal,null);for(const value of privateValues)assert.ok(!reopened.includes(value)&&!reopenError.includes(value));assert.deepEqual(JSON.parse(reopened),{reopened:true,status:phase==='managed_stopped'?'failed':'succeeded',terminalLedgerUnchanged:true,repeatedEffects:0});}
   finally{if(!reopenSettled){again.kill('SIGKILL');await bounded(reopenDone,5000);}}
  },
 });
 assert.ok(result.ok&&checked,'managed actual Broker boundary proof '+result.failures?.join(','));
}
console.log(JSON.stringify({ok:true,actualBrokerLostAfterManagedStop:true,terminalFactsCommittedWhileOffline:true,completedReplacementObservedBeforeLoss:true,ownedCleanupSettled:true,restoredPeerReopenWithoutEffects:true,limits:['generated Linux workspace','existing trusted observer pauses only after durable phase','cached verified fixture selections; no release acquisition claim']}));
