// Actual reference writers and HTTP actions over generated private state only.
import assert from 'node:assert/strict';
import {spawn,spawnSync} from 'node:child_process';
import {once} from 'node:events';
import {createInterface} from 'node:readline';
import {fileURLToPath} from 'node:url';
import {createHash,randomBytes} from 'node:crypto';
import {mkdir,writeFile,readFile,lstat,unlink} from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import {pathToFileURL} from 'node:url';
import {setTimeout as delay} from 'node:timers/promises';
export async function generate(root,bin,peer,build){
  assert.ok(path.isAbsolute(root)&&path.basename(root).startsWith('lasso-protected-'));
  const heldRoot=await lstat(root);assert.ok(heldRoot.isDirectory()&&!heldRoot.isSymbolicLink()&&heldRoot.uid===process.getuid()&&(heldRoot.mode&0o077)===0);
  assert.equal(await readFile(path.join(root,'REHEARSAL'),'utf8'),'protected-generated-only-v1\n');
  const workspace=path.join(root,'workspace'),services=path.join(root,'services');
  const privateRoot=path.join(workspace,'.service-lasso'),brokerRoot=path.join(privateRoot,'secretsbroker');
  const home=path.join(root,'home');await mkdir(home,{mode:0o700});
  const infrastructureEnv=Object.fromEntries(['PATH','SystemRoot','TEMP','TMP','TMPDIR','LANG','LC_ALL','TZ'].filter(key=>process.env[key]).map(key=>[key,process.env[key]]));
  for(const key of Object.keys(process.env))delete process.env[key];
  Object.assign(process.env,infrastructureEnv);
  for(const key of ['HOME','USERPROFILE','APPDATA','LOCALAPPDATA','XDG_CONFIG_HOME','XDG_DATA_HOME','XDG_CACHE_HOME','XDG_STATE_HOME'])process.env[key]=home;
  process.env.SERVICE_LASSO_INSTANCE_REGISTRY_PATH=path.join(root,'instances.json');
  process.env.SERVICE_LASSO_HOST_PORT_REGISTRY_PATH=path.join(root,'ports.json');
  const load=relative=>import(pathToFileURL(path.join(build,relative)));
  const {writePrivateJson}=await load('runtime/security/private-json.js');
  const {readSecretsBrokerRuntimeCredentials,secretsBrokerUnixSocketPath}=await load('runtime/broker/runtime.js');
  const {writeLocalOperatorAuthState,readLocalOperatorAuthState,materialFromState}=await load('runtime/auth/local-auth-store.js');
  const {startApiServer}=await load('server/index.js');
  const {appendServiceRecoveryHistoryEvents,readServiceRecoveryHistory}=await load('runtime/recovery/history.js');
  await mkdir(workspace,{mode:0o700});
  const workspaceId='slw_'+createHash('sha256').update(workspace.toLowerCase()).digest('hex').slice(0,24);
  const secret=()=>randomBytes(32).toString('base64url');
  const credentials={version:1,workspaceId,createdAt:new Date().toISOString(),apiToken:secret(),launchSigningKey:secret(),masterKey:secret(),
    transport:{kind:'unix-socket',socketPath:secretsBrokerUnixSocketPath(workspaceId)},transportBinding:{kind:'unix-uid',subject:String(process.getuid())},
    storePath:path.join(brokerRoot,'store.json'),auditPath:path.join(brokerRoot,'audit.jsonl'),eventsPath:path.join(brokerRoot,'events.jsonl'),wrapperPath:path.join(brokerRoot,'master-key-wrapper.json')};
  await writePrivateJson(privateRoot,path.join(brokerRoot,'runtime-credentials.json'),credentials);
  assert.equal((await readSecretsBrokerRuntimeCredentials(workspace)).workspaceId,workspaceId);
  const brokerEnv={PATH:'',SECRETSBROKER_MODE:'production',SECRETSBROKER_STATE:'ready',SECRETSBROKER_API_TOKEN:credentials.apiToken,
    SECRETSBROKER_MASTER_KEY:credentials.masterKey,SECRETSBROKER_LAUNCH_IDENTITY_SIGNING_KEY:credentials.launchSigningKey,
    SECRETSBROKER_STORE_PATH:credentials.storePath,SECRETSBROKER_AUDIT_PATH:credentials.auditPath,SECRETSBROKER_EVENTS_PATH:credentials.eventsPath};
  const initialized=spawnSync(peer,['key','initialize','--store',credentials.storePath,'--audit',credentials.auditPath],{cwd:root,env:brokerEnv,encoding:'utf8',timeout:10000,maxBuffer:131072});
  assert.equal(initialized.status,0,'generated production Broker initialization failed');
  const broker=spawn(peer,['serve','--transport','unix-socket','--unix-socket',credentials.transport.socketPath],{cwd:root,env:brokerEnv,stdio:['ignore','ignore','ignore']});
  const brokerExit=new Promise(resolve=>{broker.once('exit',(code,signal)=>resolve({code,signal}));broker.once('error',()=>resolve({error:true}));});
  let runtime,socketIdentity;
  async function bounded(promise,milliseconds,message){
    let timer;try{return await Promise.race([promise,new Promise((_,reject)=>{timer=setTimeout(()=>reject(new Error(message)),milliseconds);})]);}finally{clearTimeout(timer);}
  }
  const oldToken=secret(),token=secret(),password=secret();
  const sensitive=[oldToken,token,password,credentials.apiToken,credentials.masterKey,credentials.launchSigningKey];
  try {
    const {requestSecretsBrokerHttp}=await load('runtime/broker/ipc-transport.js');
    let ready=false;
    for(let n=0;n<100;n++){
      try{const r=await requestSecretsBrokerHttp(credentials.transport,{method:'GET',pathWithQuery:'/ready',headers:{authorization:'Bearer '+credentials.apiToken},timeoutMs:500});ready=r.status===200&&JSON.parse(r.body).ready===true;}catch{}
      if(ready)break;assert.equal(broker.exitCode,null,'generated Broker exited');await delay(40);
    }
    assert.ok(ready,'generated production Broker unavailable');
    socketIdentity=await lstat(credentials.transport.socketPath);
    assert.ok(socketIdentity.isSocket()&&socketIdentity.uid===process.getuid());
    await writeLocalOperatorAuthState(workspace,{token:oldToken,password:secret(),credentialsAcknowledged:true,persistPlaintextEnvelope:false});
    await writeLocalOperatorAuthState(workspace,{token,password,credentialsAcknowledged:true,persistPlaintextEnvelope:false});
    const auth=materialFromState(await readLocalOperatorAuthState(workspace));
    assert.ok(auth.verifyLocalSecret(token)&&auth.verifyPassword(password)&&!auth.verifyLocalSecret(oldToken));
    const serviceRoot=path.join(services,'protected-demo');await mkdir(path.join(serviceRoot,'data'),{recursive:true,mode:0o700});
    await writeFile(path.join(serviceRoot,'data/first'),'ok',{mode:0o600});
    const manifest=JSON.stringify({id:'protected-demo',name:'Protected handover demo',description:'Generated receipt fixture',enabled:true,autostart:false,
      executable:path.join(bin,'lasso-process-fixture'),args:['capture'],actions:{'append-once':{description:'Append one owned effect',command:path.join(bin,'lasso-process-fixture'),args:['task-next']}}});
    await writeFile(path.join(serviceRoot,'service.json'),manifest,{mode:0o600});
    runtime=await startApiServer({workspaceRoot:workspace,servicesRoot:services,port:0,autostart:false,monitor:false,updateScheduler:false});
    const call=async(route,body,credential=token)=>{
      const r=await fetch(runtime.url+route,{method:body===undefined?'GET':'POST',headers:{'x-service-lasso-admin-token':credential,...(body===undefined?{}:{'content-type':'application/json'})},body:body===undefined?undefined:JSON.stringify(body),signal:AbortSignal.timeout(10000)});
      const text=await r.text();for(const value of sensitive)assert.ok(!text.includes(value),'raw generated credential in HTTP response');
      return {status:r.status,body:JSON.parse(text)};
    };
    assert.equal((await call('/api/runtime/auth/local',{method:'token',token:oldToken},oldToken)).status,401);
    const login=await call('/api/runtime/auth/local',{method:'token',token},token);assert.equal(login.status,200);
    assert.ok(login.body.session.token);sensitive.push(login.body.session.token);
    assert.equal((await call('/api/services')).status,200);
    const base='/api/operator/v2/services/protected-demo';
    const form=await call(base+'/action-form');assert.equal(form.status,200);
    const preview=await call(base+'/preview',{actionId:'declared_action_run',definitionRevision:form.body.data.definitionRevision,expectedRevision:form.body.data.definitionRevision,input:{declaredActionId:'append-once'}});assert.equal(preview.status,200);
    const plan=preview.body.data;
    const execute={planId:plan.planId,idempotencyKey:'protected-handover-once-2286',expectedRevision:plan.expectedRevision,confirmationId:plan.confirmation.id,confirmationResponse:plan.confirmation.phraseKey};
    const denied=await call(base+'/execute',{...execute,confirmationResponse:'wrong'});assert.notEqual(denied.status,200);
    const accepted=await call(base+'/execute',execute);assert.equal(accepted.status,200);
    const operationId=accepted.body.data.operation.operationId;
    let operation;
    for(let n=0;n<200;n++){const r=await call('/api/operator/v2/operations/'+operationId);assert.equal(r.status,200);operation=r.body.data.operation;if(operation.outcome!==null)break;await delay(20);}
    assert.equal(operation.status,'succeeded');
    assert.equal(await readFile(path.join(serviceRoot,'data/effects'),'utf8'),'x');
    const replay=await call(base+'/execute',execute);assert.equal(replay.status,200);assert.equal(replay.body.data.operation.operationId,operationId);
    assert.equal(await readFile(path.join(serviceRoot,'data/effects'),'utf8'),'x');
    const service={manifest:{id:'protected-demo'},serviceRoot};
    await appendServiceRecoveryHistoryEvents(service,[{kind:'restart',serviceId:'protected-demo',ok:false,message:'Generated interrupted handover observation',at:new Date().toISOString()}]);
    assert.ok((await readServiceRecoveryHistory(service,{strict:true})).events.length>0);
    // The independent old owner is stopped before later native preflight.
    await runtime.stop();runtime=undefined;
    const claimant=spawn(process.execPath,[fileURLToPath(new URL('./active-claim.mjs',import.meta.url))],{cwd:root,env:{PATH:'',HOME:home},stdio:['pipe','pipe','ignore']});
    const exit=once(claimant,'exit');const lines=createInterface({input:claimant.stdout});
    try{
      const claimed=once(lines,'line',{signal:AbortSignal.timeout(10000)});
      claimant.stdin.end(JSON.stringify({workspace,build}));
      const receipt=JSON.parse((await claimed)[0]);assert.equal(receipt.stage,'claimed');
    }finally{
      claimant.kill('SIGKILL');const timer=setTimeout(()=>claimant.kill('SIGKILL'),5000);
      try{const [,signal]=await bounded(exit,6000,'active claim owner teardown unconfirmed');assert.equal(signal,'SIGKILL');}finally{clearTimeout(timer);lines.close();}
    }
    const {readPrivateJson}=await load('runtime/security/private-json.js');
    const ledger=await readPrivateJson(privateRoot,path.join(privateRoot,'mcp/operations.json'));
    assert.ok(ledger.operations.some(record=>record.status==='running')&&ledger.operations.some(record=>record.status==='succeeded'));
    assert.equal(await readFile(path.join(serviceRoot,'data/effects'),'utf8'),'x');

    return {workspace,services,serviceRoot,replay:{execute,operationId,manifest},checks:['real protected runtime writer/reader','production Broker initialization/readiness','real hashed local auth with revoked token denial','typed-confirmed actual reference HTTP action','one real native leaf append and replay denial','actual reference recovery history','real durable active claim interrupted before dispatch'],secrets:sensitive};
  } finally {
    await runtime?.stop();
    if(broker.exitCode===null)broker.kill('SIGTERM');
    const timer=setTimeout(()=>broker.kill('SIGKILL'),5000);
    try{await bounded(brokerExit,6000,'Broker owner teardown unconfirmed');}finally{clearTimeout(timer);}
    if(socketIdentity){
      const current=await lstat(credentials.transport.socketPath).catch(error=>{if(error.code==='ENOENT')return null;throw error;});
      if(current){assert.ok(current.isSocket()&&current.dev===socketIdentity.dev&&current.ino===socketIdentity.ino&&current.uid===process.getuid(),'generated socket replaced; retained');await unlink(credentials.transport.socketPath);}
    }
  }
}
