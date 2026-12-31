// Actual generated Broker loss at managed durable boundaries; no production hook.
import assert from 'node:assert/strict';
import {spawn,execFileSync} from 'node:child_process';
import {tmpdir} from 'node:os';
import {once} from 'node:events';
import {readFile,writeFile,mkdir} from 'node:fs/promises';
import {join,isAbsolute,dirname} from 'node:path';
import {createHash} from 'node:crypto';
import {runSetupAcceptance} from './setup.mjs';
import {bounded} from './http-fixtures.mjs';
const bin=process.argv[2];assert.ok(isAbsolute(bin));const hash=v=>createHash('sha256').update(v).digest('hex');
const phases=[['doctor_launch_intent',false],['doctor_launch_intent',true],['restart_doctor_stop_intent',false],['restart_doctor_launch_intent',false]];
for(const [phase,simultaneous] of phases){
 let catalog,root,checked=false;const privateValues=[];
 const result=await runSetupAcceptance(bin,{
  stopAfterStopped:true,
  async onCatalog(input){
   ({catalog,root}=input);privateValues.push(root,catalog);await mkdir(join(catalog,'api'));
   const program=join(dirname(catalog),'restart-program');
   execFileSync(process.env.RUSTC??'rustc',['--edition=2024',new URL('../core/tests/fixtures/doctor_program.rs',import.meta.url).pathname,'-o',program]);
   await writeFile(join(catalog,'api/service.json'),JSON.stringify({id:'api',name:'Generated late Broker restart',description:'Owned explicit restart',executable:program,args:['sleep'],autostart:false,doctor:{enabled:true,steps:[{name:'preflight',command:program,args:['success'],timeoutSeconds:2,failurePolicy:'block'}]}}));
  },
  async onStopped(ctx){
   const brokerToken=ctx.brokerIdentity.LASSO_BROKER_STATUS_TOKEN,brokerTarget=ctx.brokerIdentity.LASSO_BROKER_STATUS_TARGET;privateValues.push(brokerToken,brokerTarget);const control=join(dirname(root),'managed-control');await mkdir(control,{mode:0o700});
   const driverEnv={PATH:'',TMPDIR:tmpdir(),RESTART_TEST_ROOT:root,RESTART_TEST_CATALOG:catalog,RESTART_TEST_CUSTODIAN:join(bin,'lasso-process-custodian'),RESTART_TEST_PHASE:phase,RESTART_TEST_CONTROL:control,RESTART_TEST_BROKER_TARGET:brokerTarget,RESTART_TEST_BROKER_TOKEN:brokerToken,...(simultaneous?{RESTART_TEST_SIMULTANEOUS:"1"}:{})};
   const child=spawn(join(bin,'examples/restart-broker'),[],{env:driverEnv,stdio:['ignore','pipe','pipe']});
   let stdout='',stderr='',settled=false,offline=false;child.stdout.on('data',c=>{stdout+=c;assert.ok(stdout.length<=8192);});child.stderr.on('data',c=>{stderr+=c;assert.ok(stderr.length<=8192);});const done=once(child,'exit').then(v=>{settled=true;return v;});
   try{
    const deadline=Date.now()+15000;while(!(await readFile(join(control,'held')).then(()=>true,()=>false))){assert.ok(!settled&&Date.now()<deadline,'restart boundary not reached');await new Promise(r=>setTimeout(r,5));}
    await ctx.stopBroker();offline=true;await writeFile(join(control,'release'),'actual peer stopped');const [code,signal]=await bounded(done,15000);assert.equal(code,0,stderr);assert.equal(signal,null);
    for(const value of privateValues)assert.ok(!stdout.includes(value)&&!stderr.includes(value));
    assert.deepEqual(JSON.parse(stdout),{actualBrokerLost:true,boundary:phase,status:'failed',committedTerminal:true,priorOwnerRetained:phase!=='restart_doctor_launch_intent',replacementLaunches:0,cleanupSettled:true});checked=true;
   }finally{
    await writeFile(join(control,'release'),'cleanup');if(!settled){child.kill('SIGKILL');await bounded(done,5000);}if(offline)await ctx.startBroker();
   }
   const again=spawn(join(bin,'examples/restart-broker'),[],{env:{...driverEnv,RESTART_TEST_REOPEN:'1'},stdio:['ignore','pipe','pipe']});let reopened='',reopenError='';again.stdout.on('data',c=>{reopened+=c;assert.ok(reopened.length<=8192);});again.stderr.on('data',c=>{reopenError+=c;assert.ok(reopenError.length<=8192);});
   let reopenSettled=false;const reopenDone=once(again,'exit').then(value=>{reopenSettled=true;return value;});
   try{const [code,signal]=await bounded(reopenDone,15000);assert.equal(code,0,reopenError);assert.equal(signal,null);for(const value of privateValues)assert.ok(!reopened.includes(value)&&!reopenError.includes(value));assert.deepEqual(JSON.parse(reopened),{reopened:true,status:'failed',terminalLedgerUnchanged:true,repeatedEffects:0});}
   finally{if(!reopenSettled){again.kill('SIGKILL');await bounded(reopenDone,5000);}}
  },
 });
 assert.ok(result.ok&&checked,'restart actual Broker boundary proof '+result.failures?.join(','));
}
console.log(JSON.stringify({ok:true,actualBrokerLostBeforeDoctor:true,simultaneousActorAndBrokerLoss:true,actualBrokerLostBeforeStop:true,actualBrokerLostBeforeLaunch:true,committedFailedParent:true,noReplacement:true,priorOwnerRetainedBeforeStop:true,stoppedAfterStop:true,restoredPeerReopenWithoutEffects:true,limits:['generated Linux workspace','trusted observer pauses only after durable phase','native driver scope; public HTTP is proved separately']}));
