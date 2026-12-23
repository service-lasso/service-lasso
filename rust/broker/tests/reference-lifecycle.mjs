// Exact pinned reference binary and native protocol example; disposable credentials only.
import assert from 'node:assert/strict';
import {spawn,spawnSync,execFileSync} from 'node:child_process';
import {randomBytes,randomUUID} from 'node:crypto';
import {mkdtemp,rm,readFile} from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import http from 'node:http';
const [broker,native]=process.argv.slice(2);
assert.ok(path.isAbsolute(broker)&&path.isAbsolute(native),'absolute reference Broker and native example required');
const root=await mkdtemp(path.join(os.tmpdir(),'lasso-broker-protocol-'));
const token=randomBytes(32).toString('base64url'), signing=randomBytes(32).toString('base64url');
const env={...Object.fromEntries(['SystemRoot','TEMP','TMP'].filter(k=>process.env[k]).map(k=>[k,process.env[k]])),PATH:'',
  SECRETSBROKER_MODE:'production',SECRETSBROKER_STATE:'ready',SECRETSBROKER_MASTER_KEY:randomBytes(32).toString('base64url'),
  SECRETSBROKER_API_TOKEN:token,SECRETSBROKER_LAUNCH_IDENTITY_SIGNING_KEY:signing,SECRETSBROKER_STORE_PATH:path.join(root,'store.json'),SECRETSBROKER_AUDIT_PATH:path.join(root,'audit.jsonl'),SECRETSBROKER_EVENTS_PATH:path.join(root,'events.jsonl')};
const service='sample',workspace='fixture',namespace='services/sample',reference='sample.TOKEN',fullRef=namespace+'/'+reference;
let child,exited,closed=false;
async function bounded(promise,ms,message){let timer;try{return await Promise.race([promise,new Promise((_,reject)=>timer=setTimeout(()=>reject(new Error(message)),ms))])}finally{clearTimeout(timer)}}
try {
  execFileSync(broker,['key','initialize','--store',env.SECRETSBROKER_STORE_PATH,'--audit',env.SECRETSBROKER_AUDIT_PATH],{env,cwd:root,timeout:10000});
  const windows=process.platform==='win32';
  const socket=windows?String.raw`\\.\pipe\lasso-broker-${randomUUID()}`:path.join(root,'broker.sock');
  const kind=windows?'windows-sid':'unix-uid';
  const subject=windows?execFileSync(path.join(process.env.SystemRoot,'System32','whoami.exe'),['/user','/fo','csv','/nh'],{encoding:'utf8',timeout:5000}).match(/S-1-[0-9-]+/)[0]:String(process.getuid());
  const target=(windows?'pipe:':'unix:')+socket;
  const transportArgs=windows?['--transport','windows-named-pipe','--named-pipe',socket,'--named-pipe-allowed-sid',subject]:['--transport','unix-socket','--unix-socket',socket];
  child=spawn(broker,['serve',...transportArgs],{env,cwd:root,stdio:['ignore','ignore','pipe']});
  let stderr='';child.stderr.on('data',chunk=>{stderr=(stderr+chunk).slice(-8192)});
  exited=new Promise(resolve=>{child.once('exit',(code,signal)=>resolve({code,signal}));child.once('error',error=>resolve({error:error.message}))});
  let ready=false;
  for(let n=0;n<100;n++){
    try{ready=await new Promise(resolve=>{
      const request=http.request({socketPath:socket,path:'/ready',headers:{'x-secretsbroker-token':token},signal:AbortSignal.timeout(500)},response=>{
        let text='';response.on('data',chunk=>{text+=chunk;if(text.length>8192)request.destroy()});response.on('end',()=>{try{resolve(response.statusCode===200&&JSON.parse(text).ready===true)}catch{resolve(false)}});response.on('error',()=>resolve(false));
      });request.on('error',()=>resolve(false));request.end();
    })}catch{}
    if(ready)break;if(child.exitCode!==null)throw new Error('reference Broker exited: '+stderr.replaceAll(token,'[token]').replaceAll(signing,'[signing]').replaceAll(env.SECRETSBROKER_MASTER_KEY,'[master]'));await new Promise(resolve=>setTimeout(resolve,40));
  }
  assert.ok(ready,'reference Broker readiness');
  function lease(operations=['resolve','create','rotate'],refs=[fullRef],expires=Date.now()+120000,namespaces=[namespace]){
    const args=['admin','launch-lease','issue','--service-id',service,'--workspace-id',workspace,'--jti',randomUUID(),'--issued-at',new Date(Math.min(Date.now()-1000,expires-60000)).toISOString(),'--expires-at',new Date(expires).toISOString(),'--transport-binding-kind',kind,'--transport-binding-subject',subject];
    for(const allowedNamespace of namespaces)args.push('--allowed-namespace',allowedNamespace);
    for(const operation of operations)args.push('--operation',operation);
    for(const ref of refs)args.push('--allowed-ref',ref);
    const output=JSON.parse(execFileSync(broker,args,{env,cwd:root,timeout:10000,encoding:'utf8',maxBuffer:65536}));assert.equal(output.outcome,'ready');return output.lease;
  }
  function invoke(action,expected='',identity=lease(),denied=false,selectedRef=reference){
    const input={target,token,lease:identity,service,workspace,namespace,reference:selectedRef,expected,requestId:randomUUID(),action};
    const response=spawnSync(native,[],{input:JSON.stringify(input),env:{...Object.fromEntries(['SystemRoot','TEMP','TMP'].filter(k=>process.env[k]).map(k=>[k,process.env[k]])),PATH:''},cwd:root,encoding:'utf8',timeout:10000,maxBuffer:65536});
    const result=response.stdout;
    for(const secret of [token,signing,expected].filter(Boolean))assert.ok(!(result+response.stderr).includes(secret));
    assert.equal(response.status,denied?1:0,response.stderr);
    if(denied){assert.match(response.stderr,/^Denied/);return {denied:true}}
    return JSON.parse(result);
  }
  assert.deepEqual(invoke('resolve'),{resolved:false,outcome:'missing_ref'});
  assert.deepEqual(invoke('resolve','',lease(['resolve'],[fullRef],Date.now()-1000),true),{denied:true});
  assert.deepEqual(invoke('generate','',lease(['create'],[namespace+'/sample.GENERATED']),false,'sample.GENERATED'),{generated:true});
  assert.deepEqual(invoke('resolve','',lease(['resolve'],[namespace+'/sample.GENERATED']),false,'sample.GENERATED'),{resolved:true,matches:false});
  const auto='sample.AUTO',optional='sample.OPTIONAL';
  const manifest={id:service,broker:{imports:[{namespace,ref:auto,as:'TOKEN',required:true},{namespace,ref:optional,as:'OPTIONAL',required:false}],accessPolicy:{serviceId:service,workspace,grants:[{namespace,refs:[auto,optional],operations:['resolve','create'],purpose:'disposable materialization proof'}]},writeback:{allowedNamespaces:[namespace],allowedOperations:['create'],allowedRefs:[auto],allowOverwrite:false,generatedSecrets:[{ref:auto,source:'broker:generate',required:true}]},exports:[{namespace,ref:auto,source:'broker:generate',required:true}]}};
  function materialize(count,selectedManifest=manifest,denied=false){
    const entries=[...selectedManifest.broker.imports,...selectedManifest.broker.exports];
    const leases=Array.from({length:count},()=>lease(['resolve','create'],[...new Set(entries.map(i=>i.namespace+'/'+i.ref))],Date.now()+120000,[...new Set(entries.map(i=>i.namespace))]));
    const input={target,token,lease:{},service,workspace,namespace,reference:auto,expected:'',requestId:randomUUID(),action:'materialize',leases,manifest:selectedManifest};
    const response=spawnSync(native,[],{input:JSON.stringify(input),env:{...Object.fromEntries(['SystemRoot','TEMP','TMP'].filter(k=>process.env[k]).map(k=>[k,process.env[k]])),PATH:''},cwd:root,encoding:'utf8',timeout:10000,maxBuffer:65536});
    assert.equal(response.status,denied?1:0,response.stderr);if(denied){assert.match(response.stderr,/^Denied/);return;}const result=JSON.parse(response.stdout);assert.equal(result.materialized,true);assert.ok(result.length>=32);assert.equal(result.optionalAbsent,true);assert.equal(result.leasesUsed,count);return result.digest;
  }
  assert.equal(materialize(3),materialize(1),'warm launch preserves the generated producer');
  const blocked=structuredClone(manifest);blocked.broker.imports[1].required=true;
  blocked.broker.imports[0].ref='sample.BLOCKED';blocked.broker.writeback.allowedRefs=['sample.BLOCKED'];blocked.broker.writeback.generatedSecrets[0].ref='sample.BLOCKED';blocked.broker.exports[0].ref='sample.BLOCKED';blocked.broker.accessPolicy.grants[0].refs=['sample.BLOCKED',optional];
  materialize(1,blocked,true);
  assert.deepEqual(invoke('resolve','',lease(['resolve'],[namespace+'/sample.BLOCKED']),false,'sample.BLOCKED'),{resolved:false,outcome:'missing_ref'});

  const cross=structuredClone(manifest),otherNamespace=namespace+'/unavailable',leaf='sample.COLLISION';
  cross.broker.imports=[{namespace:otherNamespace,ref:leaf,as:'TOKEN',required:true}];
  cross.broker.writeback.allowedRefs=[leaf];cross.broker.writeback.generatedSecrets[0].ref=leaf;cross.broker.exports[0].ref=leaf;
  cross.broker.accessPolicy.grants=[{namespace:otherNamespace,refs:[leaf],operations:['resolve'],purpose:'missing external input'},{namespace,refs:[leaf],operations:['resolve','create'],purpose:'separate local producer'}];
  materialize(3,cross,true);
  assert.deepEqual(invoke('resolve','',lease(['resolve'],[namespace+'/'+leaf]),false,leaf),{resolved:false,outcome:'missing_ref'},'a different namespace producer must remain untouched');

  const first=randomBytes(32).toString('base64url');
  assert.deepEqual(invoke('create',first,lease(['resolve']),true),{denied:true});
  assert.deepEqual(invoke('create',first),{written:true});
  assert.deepEqual(invoke('resolve',first),{resolved:true,matches:true});
  const once=lease(['resolve']);invoke('resolve',first,once);
  assert.deepEqual(invoke('resolve',first,once,true),{denied:true});
  assert.deepEqual(invoke('resolve','',lease(['resolve'],['services/sample/other'])),{resolved:false,outcome:'policy_denied'});
  const second=randomBytes(32).toString('base64url');assert.deepEqual(invoke('rotate',second),{written:true});
  assert.deepEqual(invoke('resolve',second),{resolved:true,matches:true});
  const stored=await readFile(env.SECRETSBROKER_STORE_PATH,'utf8');for(const secret of [first,second])assert.ok(!stored.includes(secret),'encrypted reference store');
  child.kill('SIGTERM');await bounded(exited,8000,'reference Broker teardown');closed=true;
  console.log(JSON.stringify({suite:'native-broker-protocol',ok:true,cases:['missing','broker-generation','cold-materialization','warm-no-overwrite','optional-import','required-input-denial-before-generation','cross-namespace-denial-before-generation','create','resolve','lease-replay-denial','scope-denial','expired-lease-denial','write-operation-denial','rotate','encrypted-store','no-secret-output']}));
}finally{
  if(child&&!closed){child.kill('SIGTERM');await bounded(exited,8000,`reference teardown unconfirmed; retained ${root}`)}
  if(!child||child.exitCode!==null||child.signalCode!==null)await rm(root,{recursive:true,force:true});
  else throw new Error(`reference teardown unconfirmed; retained ${root}`);
}
