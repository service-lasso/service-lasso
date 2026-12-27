// Focused protected enrollment/readiness proof; full first-run migration stays unqualified.
import assert from 'node:assert/strict';
import {spawn,spawnSync} from 'node:child_process';
import {randomBytes,createHash} from 'node:crypto';
import {mkdtemp,mkdir,writeFile,rm,readFile} from 'node:fs/promises';
import {join,isAbsolute,resolve} from 'node:path';
import {tmpdir,userInfo} from 'node:os';
import http from 'node:http';
import {fileURLToPath,pathToFileURL} from 'node:url';
import {fixture} from './http-fixtures.mjs';

export async function runBrokerConsumerAcceptance(bin, {onInitialized,onRestart} = {}) {
 let consumerProof;
 assert.ok(bin&&isAbsolute(bin),'ABSOLUTE_BIN_DIR required');
 assert.ok(onInitialized===undefined||typeof onInitialized==='function');
 assert.ok(onRestart===undefined||typeof onRestart==='function');
 const {writePrivateJson}=await import(new URL('../../dist/runtime/security/private-json.js',import.meta.url));
 const {secretsBrokerUnixSocketPath}=await import(new URL('../../dist/runtime/broker/runtime.js',import.meta.url));
 let result;
 let stage='initialization';
 const gateway=join(bin,'lasso-gateway');
const parent=await mkdtemp(join(tmpdir(),'sl2300-enrollment-')),root=join(parent,'workspace');
let child,done,native,clean=true,success=false,brokerIdentity={};
const admin=randomBytes(32).toString('hex'),observer=randomBytes(32).toString('hex');
const launch=async()=>{native=fixture(gateway,[root,join(parent,'catalog'),join(bin,'lasso-process-custodian'),join(bin,'lasso-api')],{PATH:'',TMPDIR:tmpdir(),SERVICE_LASSO_API_TOKEN:admin,LASSO_OBSERVER_TOKEN:observer,LASSO_BROKER_WORKSPACE:'1',...brokerIdentity});return native.ready;};
const read=async(api,path,token,method='GET',body)=>{const r=await fetch(api+path,{method,headers:{...(token?{authorization:'Bearer '+token}:{}),...(body?{'content-type':'application/json'}:{})},body:body&&JSON.stringify(body),signal:AbortSignal.timeout(10000)});if(path==='/api/setup/status')assert.equal(r.headers.get('cache-control'),'no-store');const text=await r.text();for(const secret of [root,admin,observer])assert.ok(!text.includes(secret));const bodyValue=JSON.parse(text);if(path==='/api/setup/status'&&r.status===200)assert.equal(bodyValue.setup.operator.osUsername,userInfo().username);return {status:r.status,body:bodyValue};};
const bounded=async(p,ms)=>{let timer;try{return await Promise.race([p,new Promise((_,reject)=>timer=setTimeout(()=>reject(Error('bound')),ms))]);}finally{clearTimeout(timer);}};
const command=(args,env={PATH:'',TMPDIR:tmpdir()})=>spawnSync(gateway,args,{env:{...env,TMPDIR:tmpdir()},encoding:'utf8',timeout:10000});
try{
 assert.equal(process.platform,'linux','this focused producer proof currently requires Linux; Windows qualification remains open');
 stage='pinned-broker-acquisition';
 const peerRoot=join(parent,'peer');await mkdir(peerRoot,{mode:0o700});
 const acquired=spawnSync('python3',[fileURLToPath(new URL('../broker/tests/acquire-reference.py',import.meta.url)),peerRoot],{encoding:'utf8',timeout:110000,maxBuffer:16384,env:{PATH:process.env.PATH??''}});
 assert.equal(acquired.status,0,'pinned reference Broker acquisition');
 const peer=JSON.parse(acquired.stdout);assert.equal(peer.release,'2026.10.15-3590178');
 const broker=peer.binary;assert.equal(broker,join(peerRoot,'secretsbroker'));
 stage='fresh-workspace-custody';
 assert.equal(command(['--prepare-broker-workspace',root]).status,0);
 assert.notEqual(command(['--prepare-broker-workspace',root]).status,0);
 await mkdir(join(parent,'catalog/demo'),{recursive:true});
 await writeFile(join(parent,'catalog/demo/service.json'),JSON.stringify({id:'demo',name:'Demo',executable:join(bin,'lasso-process-fixture'),args:['sleep']}));
 const pristine=await readFile(join(root,'.service-lasso/native-state/state.json'),'utf8');
 let api=await launch();
 stage='fresh-http-readiness';
 const fresh=await read(api,'/api/setup/status');assert.equal(fresh.status,200);assert.equal(fresh.body.setup.state,'setup_required');assert.equal(fresh.body.setup.vault.ready,false);
 assert.equal((await read(api,'/api/setup/bootstrap',null,'POST',{})).status,503);
 assert.equal((await read(api,'/api/services/demo/start',admin,'POST',{confirm:true})).status,403);
 assert.equal(await native.close(),true);native=null;
 assert.equal(await readFile(join(root,'.service-lasso/native-state/state.json'),'utf8'),pristine,'fresh listener leaves origin pristine');
 stage='protected-broker-producer';
 const dir=join(root,'.service-lasso/secretsbroker');
 const workspaceId='slw_'+createHash('sha256').update(root.toLowerCase()).digest('hex').slice(0,24);
 const socket=secretsBrokerUnixSocketPath(workspaceId);
 const c={version:1,workspaceId,createdAt:new Date().toISOString(),apiToken:randomBytes(32).toString('base64url'),launchSigningKey:randomBytes(32).toString('base64url'),masterKey:randomBytes(32).toString('base64url'),transport:{kind:'unix-socket',socketPath:socket},transportBinding:{kind:'unix-uid',subject:String(process.getuid())},storePath:join(dir,'store.json'),auditPath:join(dir,'audit.jsonl'),eventsPath:join(dir,'events.jsonl'),wrapperPath:join(dir,'master-key-wrapper.json')};
 await writePrivateJson(join(root,'.service-lasso'),join(dir,'runtime-credentials.json'),c);
 const env={PATH:'',TMPDIR:tmpdir(),SECRETSBROKER_MODE:'production',SECRETSBROKER_STATE:'ready',SECRETSBROKER_MASTER_KEY:c.masterKey,SECRETSBROKER_API_TOKEN:c.apiToken,SECRETSBROKER_LAUNCH_IDENTITY_SIGNING_KEY:c.launchSigningKey,SECRETSBROKER_STORE_PATH:c.storePath,SECRETSBROKER_AUDIT_PATH:c.auditPath,SECRETSBROKER_EVENTS_PATH:c.eventsPath};
 const key=spawnSync(broker,['key','initialize','--store',c.storePath,'--audit',c.auditPath],{env,cwd:root,encoding:'utf8',timeout:10000});
 assert.equal(key.status,0,'real key initialization');
 const enrollment={PATH:'',TMPDIR:tmpdir(),LASSO_BROKER_STATUS_TARGET:'unix:'+socket,LASSO_BROKER_STATUS_TOKEN:c.apiToken};
 brokerIdentity={LASSO_BROKER_STATUS_TARGET:enrollment.LASSO_BROKER_STATUS_TARGET,LASSO_BROKER_STATUS_TOKEN:enrollment.LASSO_BROKER_STATUS_TOKEN};
 const before=await readFile(join(root,'.service-lasso/native-state/state.json'),'utf8');
 assert.notEqual(command(['--enroll-broker-workspace',root],enrollment).status,0,'absent genuine Broker denied');
 assert.equal(await readFile(join(root,'.service-lasso/native-state/state.json'),'utf8'),before);
 const startBroker=async()=>{
 child=spawn(broker,['serve','--transport','unix-socket','--unix-socket',socket],{env,cwd:root,stdio:'ignore'});
 done=new Promise(resolve=>{child.once('close',(code,signal)=>resolve({code,signal}));child.once('error',()=>resolve({error:true}));});
 let ready=false;
 for(let i=0;i<80&&!ready;i++){
  ready=await new Promise(resolve=>{const request=http.request({socketPath:socket,path:'/ready',headers:{'x-secretsbroker-token':c.apiToken},signal:AbortSignal.timeout(500)},response=>{let bytes='';response.on('data',chunk=>{bytes+=chunk;if(bytes.length>8192)request.destroy();});response.on('end',()=>{try{resolve(response.statusCode===200&&JSON.parse(bytes).ready===true);}catch{resolve(false);}});response.on('error',()=>resolve(false));});request.on('error',()=>resolve(false));request.end();});
  if(!ready){assert.equal(child.exitCode,null);await new Promise(resolve=>setTimeout(resolve,40));}
 }
 assert.ok(ready,'real Broker ready');
 };
 await startBroker();
 assert.notEqual(command(['--enroll-broker-workspace',root],{...enrollment,LASSO_BROKER_STATUS_TOKEN:randomBytes(32).toString('hex')}).status,0);
 assert.equal(await readFile(join(root,'.service-lasso/native-state/state.json'),'utf8'),before);
 const fixtureProgram=join(bin,'examples/broker-fixture');
 const manifest=(missing=false)=>({id:'consumer',name:'Consumer',depend_on:['ordinary'],executable:fixtureProgram,args:['consumer'],env:{TOKEN:'${token}',OPTIONAL:'${optional}',...(missing?{MISSING:'${requiredAbsent}'}:{})},broker:{enabled:true,imports:[{namespace:'services/consumer',ref:'token',as:'TOKEN',required:true,onChange:{mode:'restart'}},{namespace:'shared/sample',ref:'optional',as:'OPTIONAL',required:false},...(missing?[{namespace:'services/consumer',ref:'requiredAbsent',as:'MISSING',required:true}]:[])],exports:[{namespace:'services/consumer',ref:'token',source:'broker:generate',required:true}],accessPolicy:{serviceId:'consumer',workspace:c.workspaceId,grants:[{namespace:'services/consumer',refs:['token','requiredAbsent'],operations:['resolve','create','rotate'],purpose:'private generated consumer proof'},{namespace:'shared/sample',refs:['optional'],operations:['resolve'],purpose:'optional proof input'}]},writeback:{allowedNamespaces:['services/consumer'],allowedOperations:['create','rotate'],allowedRefs:['token'],allowOverwrite:false,generatedSecrets:[{ref:'token',source:'broker:generate',operation:'create',required:true}]}}});
 const catalog=join(parent,'catalog');
 await mkdir(join(catalog,'ordinary'));await mkdir(join(catalog,'consumer'));
 await writeFile(join(catalog,'ordinary/service.json'),JSON.stringify({id:'ordinary',name:'Ordinary',executable:fixtureProgram,args:['ordinary']}));
 const setManifest=async(missing=false)=>writeFile(join(catalog,'consumer/service.json'),JSON.stringify(manifest(missing)));
 await setManifest();
 await mkdir(join(catalog,'unrelated'));
 await writeFile(join(catalog,'unrelated/service.json'),JSON.stringify({id:'unrelated',name:'Unrelated',executable:fixtureProgram,args:['ordinary'],broker:{imports:[{namespace:'other/consumer',ref:'token',as:'OTHER_TOKEN',required:false,onChange:{mode:'restart'}}],accessPolicy:{serviceId:'unrelated',workspace:c.workspaceId,grants:[{namespace:'other/consumer',refs:['token'],operations:['resolve'],purpose:'separate namespace proof'}]}}}));
 const consumerInput=(mode,token=c.apiToken)=>({root,catalog,custodian:join(bin,'lasso-process-custodian'),program:broker,sha256:'555c23a6f0925e34351e797f414c3a58db67aaa889a4c7462de8b000dcd2bf9a',target:'unix:'+socket,token,signingKey:c.launchSigningKey,bindingKind:c.transportBinding.kind,bindingSubject:c.transportBinding.subject,mode});
 stage="private-consumer-driver";
 const runConsumer=(mode,token=c.apiToken)=>{
   const input=consumerInput(mode,token);
   const result=spawnSync(join(bin,'examples/broker-consumer'),[],{input:JSON.stringify(input),env:{PATH:'',TMPDIR:tmpdir()},encoding:'utf8',timeout:30000,maxBuffer:262144});
   assert.ok(!result.error&&typeof result.stdout==='string'&&typeof result.stderr==='string','consumer driver did not complete');
   for(const raw of [c.apiToken,c.masterKey,c.launchSigningKey,root,socket])assert.ok(!(result.stdout+result.stderr).includes(raw),'private helper output redacted');
   assert.equal(result.status,0,'native private consumer proof');return JSON.parse(result.stdout);
 };
 const unconfirmedBefore=await readFile(join(root,'.service-lasso/native-state/state.json'),'utf8');
 assert.deepEqual(runConsumer('admit'),{denied:true},'ready peer alone grants no workspace authority');
 assert.equal(await readFile(join(root,'.service-lasso/native-state/state.json'),'utf8'),unconfirmedBefore);
 stage='genuine-private-probe-enrollment';
 const enrolled=command(['--enroll-broker-workspace',root],enrollment);
 assert.equal(enrolled.status,0,'bound genuine Broker enrollment');
 assert.deepEqual(JSON.parse(enrolled.stdout),{enrolled:true});
 const state=await readFile(join(root,'.service-lasso/native-state/state.json'),'utf8');
 for(const secret of [c.apiToken,c.masterKey,c.launchSigningKey,socket,root])assert.ok(!state.includes(secret),'safe native enrollment record');
 assert.ok(JSON.parse(state).documents['broker-enrollment'].metadata.startsWith('broker-runtime-metadata-v1:'));
 stage='confirmed-native-consumer-effects';
 const confirmedBefore=await readFile(join(root,'.service-lasso/native-state/state.json'),'utf8');
 assert.deepEqual(runConsumer('admit',randomBytes(32).toString('hex')),{denied:true});
 assert.equal(await readFile(join(root,'.service-lasso/native-state/state.json'),'utf8'),confirmedBefore);
 assert.deepEqual(runConsumer('default'),{preflightDenied:true,noDependencyEffects:true});
 await setManifest(true);assert.deepEqual(runConsumer('missing'),{preflightDenied:true,noDependencyEffects:true});
 await setManifest();consumerProof=runConsumer('run');
 assert.equal(consumerProof.consumer,true);assert.equal(consumerProof.warmStable,true);assert.equal(consumerProof.freshPid,true);assert.equal(consumerProof.optionalAbsent,true);assert.equal(consumerProof.replayNoEffects,true);
 stage='interrupted-applied-native-rotation';
 const interruptedOwner=spawn(join(bin,'examples/broker-consumer'),[],{env:{PATH:'',TMPDIR:tmpdir()},stdio:['pipe','pipe','pipe']});
 const interruptedDone=new Promise(resolve=>{interruptedOwner.once('close',(code,signal)=>resolve({code,signal}));interruptedOwner.once('error',()=>resolve({error:true}));});
 let interruptedBytes='';let interruptedError='';interruptedOwner.stderr.on('data',b=>{interruptedError+=b;assert.ok(interruptedError.length<8192);});
 const reached=new Promise((resolve,reject)=>{interruptedOwner.stdout.on('data',b=>{interruptedBytes+=b;try{assert.ok(interruptedBytes.length<8192);if(interruptedBytes.includes('\n')){assert.deepEqual(JSON.parse(interruptedBytes.trim()),{phase:'broker_rotation_applied'});resolve();}}catch(e){reject(e);}});interruptedOwner.once('close',()=>reject(Error('native interruption hook exited early')));});
 interruptedOwner.stdin.end(JSON.stringify(consumerInput('crash')));
 try{await bounded(reached,15000);interruptedOwner.kill('SIGKILL');const ended=await bounded(interruptedDone,5000);assert.equal(ended.signal,'SIGKILL');}
 finally{if(interruptedOwner.exitCode===null&&interruptedOwner.signalCode===null){interruptedOwner.kill('SIGKILL');await bounded(interruptedDone,5000);}}
 for(const raw of [c.apiToken,c.masterKey,c.launchSigningKey])assert.ok(!(interruptedBytes+interruptedError).includes(raw));
 const pending=JSON.parse(await readFile(join(root,'.service-lasso/native-state/state.json'),'utf8'));assert.equal(pending.documents['lifecycle-v1'].receipts['f'.repeat(64)].outcome,null);
 consumerProof.interruption=runConsumer('recover');
 const nativeState=await readFile(join(root,'.service-lasso/native-state/state.json'),'utf8');
 for(const raw of [c.apiToken,c.masterKey,c.launchSigningKey,socket])assert.ok(!nativeState.includes(raw),'native journal excludes Broker credentials');
 api=await launch();
 const initialized=await read(api,'/api/setup/status');assert.equal(initialized.body.setup.vault.ready,true);
 stage='initialized-trusted-hook';
 if(onInitialized)await onInitialized({api,observer,admin});
 assert.equal((await read(api,'/api/setup/bootstrap',null,'POST',{})).status,409);
 stage='broker-unavailability-and-restart';
 child.kill('SIGTERM');await bounded(done,3000);child=null;
 const unavailableBefore=await readFile(join(root,'.service-lasso/native-state/state.json'),'utf8');
 assert.deepEqual(runConsumer('admit'),{denied:true},'stored presence cannot authorize an unavailable private peer');
 assert.equal(await readFile(join(root,'.service-lasso/native-state/state.json'),'utf8'),unavailableBefore);
 assert.equal((await read(api,'/api/setup/status')).body.setup.vault.ready,true,'unavailable Broker remains initialized');
 await startBroker();
 assert.equal(await native.close(),true);native=null;
 api=await launch();assert.equal((await read(api,'/api/setup/status')).body.setup.setupMode,false,'restart preserves initialization');
 stage='restart-trusted-hook';
 if(onRestart)await onRestart({api,observer,admin});
 assert.equal(await native.close(),true);native=null;
 success=true;result={suite:'broker-core-consumers',ok:true,consumer:consumerProof,proof:'real private Broker enrollment and native consumers',passed:['new-only-origin','protected-reference-identity','real-key-initialize','missing-private-probe-denied-without-write','wrong-private-token-denied-without-write','genuine-bound-probe-commits-authority','no-private-material-in-native-enrollment-record','fresh-public-http-without-lifecycle-write','fresh-effect-denial','bootstrap-unavailable','initialized-public-http','unavailable-remains-initialized','restart-preserves-initialization','genuine-private-broker-restart'],qualified:false,hooks:{initialized:Boolean(onInitialized),restart:Boolean(onRestart)},outsideNativeProof:['native-fresh-bootstrap','protected-local-operator-authentication','windows-producer-qualification','packaged-admin-browser']};
}catch{result={suite:'broker-core-consumers',ok:false,qualified:false,failures:[stage]};}finally{
 if(native&&!await native.close())clean=false;
 if(child){child.kill('SIGTERM');try{await bounded(done,3000);}catch{clean=false;child.kill('SIGKILL');try{await bounded(done,2000);}catch{child.unref();}}}
 if(clean&&success)await rm(parent,{recursive:true,force:true});else{console.error('retained owned setup fixture '+parent);if(!result)result={ok:false,qualified:false};result.ok=false;}
}
 return result;
}
if(process.argv[1]&&pathToFileURL(resolve(process.argv[1])).href===import.meta.url){
 const result=await runBrokerConsumerAcceptance(process.argv[2]);result.focused=process.argv.includes('--focused');result.remainingGroups=['production-protected-credential-connector','external-change-event-and-production-operator-integration','Windows-native-Broker-consumers'];console.log(JSON.stringify(result));process.exitCode=Number(!result.ok||!result.focused);
}
