// Generated Linux PTYs only. Private bytes and grants never enter the receipt.
import assert from 'node:assert/strict';
import {spawnSync} from 'node:child_process';
import {createHash,randomBytes} from 'node:crypto';
import {mkdtemp,mkdir,writeFile,readFile,rm,readdir,lstat,rename} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {join,isAbsolute} from 'node:path';
import {setTimeout as delay} from 'node:timers/promises';
import {fixture} from './http-fixtures.mjs';
import {fileURLToPath} from 'node:url';
const bin=process.argv[2],nativeOnly=process.argv[3]==='--native-only';
assert.ok(bin&&isAbsolute(bin)&&process.platform==='linux');
const client=process.env.TERMINAL_RUST_CLIENT_PROBE,clientHash=process.env.TERMINAL_RUST_CLIENT_SHA256;
const clientSource='25e8c1592b3027cb07af6fc1150bfebc6fc4d7f3';
const goClient=process.env.TERMINAL_GO_CLIENT_PROBE,goHash=process.env.TERMINAL_GO_CLIENT_SHA256;
const goSource='c8009ca37ce4dd4e198c00b16d94e72eee4c6a1b';
const catalogRequested=process.env.TERMINAL_CATALOG_ECHO==='1';
const uiBundle=process.env.TERMINAL_CATALOG_UI_BUNDLE,uiBinary=process.env.TERMINAL_CATALOG_UI_TUI;
assert.ok(!(uiBundle||uiBinary)||(catalogRequested&&isAbsolute(uiBundle??'')&&isAbsolute(uiBinary??'')));
const echoPin='1ef3c0e61e7450d3eadfbbb62e87ecd50693b964b82e304fae014ce93425b078';
assert.ok(nativeOnly||(client&&/^[a-f0-9]{64}$/.test(clientHash??'')&&process.env.TERMINAL_RUST_CLIENT_REVISION===clientSource
  &&goClient&&/^[a-f0-9]{64}$/.test(goHash??'')&&process.env.TERMINAL_GO_CLIENT_REVISION===goSource),'pinned actual consumers required');
const root=await mkdtemp(join(tmpdir(),'sl-terminal-http-')),work=join(root,'workspace'),catalog=join(root,'services');
const admin=randomBytes(32).toString('hex'),observer=randomBytes(32).toString('hex');
const secrets=new Set([admin,observer]),witnessed=new Set();
const hash=bytes=>createHash('sha256').update(bytes).digest('hex');
const identity=secret=>({'x-service-lasso-admin-token':secret}),browser=secret=>({authorization:'Bearer '+secret});
const endpoint=(id='demo',suffix='')=>`/api/operator/v2/services/${id}/terminal${suffix}`;
let owner,origin,pins,stage='prepare',passed=false,clientReceipt=null,goReceipt=null,catalogReceipt=null;
async function binaryPins(){
  const pins={};for(const name of ['lasso-gateway','lasso-api','lasso-process-custodian','lasso-process-fixture']){
    const path=join(bin,name),m=await lstat(path);assert.ok(m.isFile()&&!m.isSymbolicLink());pins[name]=hash(await readFile(path));
  }return pins;
}
async function request(path,{body,method,headers={},auth=identity(admin),status=200,raw}={}){
  const response=await fetch(origin+path,{method:method??(body===undefined&&raw===undefined?'GET':'POST'),
    headers:{...auth,'content-type':'application/json',...headers},
    ...(raw===undefined?(body===undefined?{}:{body:JSON.stringify(body)}):{body:raw}),signal:AbortSignal.timeout(20000)});
  assert.equal(response.status,status,'unexpected bounded HTTP outcome');const value=JSON.parse(await response.text());
  if(!path.startsWith('/api/operator/v2/'))return value;
  assert.equal(response.headers.get('cache-control'),'no-store');assert.equal(value.contractVersion,'service-lasso-operator.v2');
  assert.equal(new Date(value.generatedAt).toISOString(),value.generatedAt);assert.ok(typeof value.requestId==='string'&&value.requestId.length<=256);
  assert.deepEqual(Object.keys(value).sort(),['contractVersion',status===200?'data':'error','generatedAt','requestId'].sort());
  if(status===200){
    const data=value.data;for(const token of [data.leaseToken,data.controllerToken,data.confirmation?.phraseKey])if(token)secrets.add(token);return data;
  }
  assert.deepEqual(Object.keys(value.error).sort(),['code','fieldErrors','messageKey','retryability']);
  assert.deepEqual(value.error.fieldErrors,[]);assert.equal(value.error.messageKey,'operator.error.'+value.error.code);return value.error;
}
async function open(){
  owner=fixture(join(bin,'lasso-gateway'),[work,catalog,join(bin,'lasso-process-custodian'),join(bin,'lasso-api')],{
    PATH:'',HOME:root,USERPROFILE:root,XDG_CONFIG_HOME:root,XDG_STATE_HOME:root,SERVICE_LASSO_API_TOKEN:admin,LASSO_OBSERVER_TOKEN:observer,
    SERVICE_LASSO_INSTANCE_REGISTRY_PATH:join(root,'instances.json'),SERVICE_LASSO_HOST_PORT_REGISTRY_PATH:join(root,'ports.json'),
  });origin=await owner.ready;
}
const lifecycle=(id,action)=>request(`/api/services/${id}/${action}`,{body:{confirm:true}});
const attach=(id='demo',auth=identity(admin))=>request(endpoint(id,'/attach'),{body:{},auth});
const leaseHeaders=viewer=>({'x-service-lasso-terminal-viewer':viewer.leaseToken});
const controlHeaders=(viewer,control)=>({...leaseHeaders(viewer),'x-service-lasso-terminal-controller':control.controllerToken});
async function enable(viewer,auth=identity(admin),id='demo'){
  const preview=await request(endpoint(id,'/input/preview'),{body:{},headers:leaseHeaders(viewer),auth});
  assert.equal(preview.actionId,'terminal_input_enable');assert.deepEqual(preview.effects,['enable_terminal_input']);
  const body={planId:preview.planId,confirmationId:preview.confirmation.id,confirmationResponse:preview.confirmation.phraseKey};
  return {preview,body,control:await request(endpoint(id,'/input/enable'),{body,headers:leaseHeaders(viewer),auth})};
}
async function output(viewer,{id='demo',auth=identity(admin),after=0}={}){
  const page=await request(endpoint(id,`/output?after=${after}`),{headers:leaseHeaders(viewer),auth});assert.ok(page.frames.length<=16&&page.sequence<=page.latestSequence);
  const chunks=page.frames.flatMap(frame=>{assert.ok(frame.dataBase64Parts.length>=1&&frame.dataBase64Parts.length<=22);return frame.dataBase64Parts.map(text=>{
    assert.ok(text.length<=4096&&text.length%4===0);const raw=Buffer.from(text,'base64');assert.equal(raw.toString('base64'),text);return raw;
  });});const bytes=Buffer.concat(chunks);assert.ok(bytes.length<=65536);return {page,bytes};
}
async function until(viewer,witness,options={}){
  const deadline=Date.now()+10000;do{const last=await output(viewer,options);if(last.bytes.includes(Buffer.from(witness)))return last;await delay(10);}while(Date.now()<deadline);
  throw new Error('bounded terminal witness unavailable');
}
async function receipt(id){
  const queue=[join(work,'.service-lasso/native-state/services/run',id)];let visited=0;
  while(queue.length){const dir=queue.shift();for(const entry of await readdir(dir,{withFileTypes:true})){
    assert.ok(++visited<=4096&&!entry.isSymbolicLink());const path=join(dir,entry.name);
    if(entry.isDirectory())queue.push(path);else if(entry.name==='v2-input-receipt')return readFile(path);
  }}return null;
}
try{
  pins=await binaryPins();await mkdir(work,{mode:0o700});await mkdir(catalog);
  for(const [id,args,terminal] of [['demo',['pty'],true],['raw',['pty-v2'],true],['plain',['sleep'],false]]){
    await mkdir(join(catalog,id));await writeFile(join(catalog,id,'service.json'),JSON.stringify({id,name:id,
      version:'1',description:'Disposable terminal fixture',
      executable:join(bin,'lasso-process-fixture'),args,...(terminal?{terminal:{enabled:true,rows:24,cols:80},env:{PTY_TAIL_READY:join(root,id+'-tail-ready')}}:{})}));
  }
  if(catalogRequested){
    assert.equal(process.arch,'x64');const service=JSON.parse(await readFile(new URL('../../services/echo-tui/service.json',import.meta.url),'utf8'));
    assert.equal(service.artifact.source.tag,'2026.10.28-75d046b');service.artifact.platforms.linux.sha256=echoPin;
    await mkdir(join(catalog,'echo-tui'));await writeFile(join(catalog,'echo-tui/service.json'),JSON.stringify(service));
  }
  await open();stage='configured and unconfigured states';
  const stopped=await request(endpoint());assert.equal(stopped.availability.supported,true);assert.equal(stopped.availability.available,false);assert.equal(stopped.sessionId,null);
  const plain=await request(endpoint('plain'));assert.equal(plain.availability.supported,false);assert.equal(plain.inputAllowed,false);
  await request(endpoint('plain','/attach'),{body:{},status:422});await request(endpoint('plain','/input/preview'),{body:{},status:403});
  await request(endpoint('missing'),{status:404});witnessed.add('configured intent differs from native availability; undeclared and missing services refuse without launch');
  await lifecycle('demo','start');await lifecycle('raw','start');stage='authentication and transport refusals';
  await request(endpoint(),{auth:{},status:401});await request(endpoint(),{auth:identity(observer),status:403});
  await request(endpoint(),{headers:{origin:'http://foreign.invalid'},status:403});await request(endpoint(),{headers:{'x-forwarded-for':'127.0.0.1'},status:403});
  await request(endpoint('demo','/attach'),{body:{},headers:{'idempotency-key':'not-terminal'},status:400});
  await request(endpoint('demo','/attach'),{raw:'{',status:400});await request(endpoint('demo','/attach'),{raw:'{"a":1,"a":2}',status:400});
  await request(endpoint('demo','/input'),{raw:'x'.repeat(70000),status:400});
  witnessed.add('401/403/400 closed no-store handler and extractor denials; no universal Hyper parser claim');
  stage='distinct browser actors';
  const login=()=>request('/api/runtime/auth/local',{auth:{},body:{method:'token',token:admin}});
  const a=(await login()).session.token,b=(await login()).session.token;secrets.add(a);secrets.add(b);assert.notEqual(a,b);
  const va=await attach('demo',browser(a)),vb=await attach('demo',browser(b));assert.equal(va.sessionId,vb.sessionId);
  await request(endpoint('demo','/output'),{headers:leaseHeaders(va),auth:browser(b),status:403});
  const ca=await enable(va,browser(a));
  await request(endpoint('demo','/input/enable'),{body:ca.body,headers:leaseHeaders(va),auth:browser(a),status:409});
  await request(endpoint('demo','/input/enable'),{body:ca.body,headers:leaseHeaders(vb),auth:browser(b),status:409});
  await request(endpoint('demo','/input/preview'),{body:{},headers:leaseHeaders(vb),auth:browser(b),status:422});
  await request('/api/runtime/auth/logout',{body:{},auth:browser(a)});
  await request(endpoint('demo','/input'),{body:{dataBase64:'eA=='},headers:controlHeaders(va,ca.control),auth:browser(a),status:401});
  await enable(vb,browser(b));
  await request(endpoint('demo','/input'),{body:{dataBase64:'eA=='},headers:controlHeaders(vb,ca.control),auth:browser(b),status:403});
  await request(endpoint('demo','/input/disable'),{body:{},headers:leaseHeaders(vb),auth:browser(b)});
  await request(endpoint('demo','/detach'),{body:{},headers:leaseHeaders(vb),auth:browser(b)});
  await request(endpoint('demo','/output'),{headers:leaseHeaders(vb),auth:browser(b),status:403});
  witnessed.add('same-role browser isolation, one-use confirmation, exclusive control, logout and matching disable/detach');
  stage='actual consuming Rust client';
  if(client){
    assert.ok(isAbsolute(client)&&!((await lstat(client)).isSymbolicLink()));assert.equal(hash(await readFile(client)),clientHash);
    const run=spawnSync(client,['control'],{env:{PATH:'',TERMINAL_TEST_ORIGIN:origin,TERMINAL_TEST_ADMIN_TOKEN:admin,TERMINAL_TEST_SERVICE:'demo',
      TERMINAL_TEST_INPUT:'native-client-witness\n',TERMINAL_TEST_EXPECT_TEXT:'accepted=native-client-witness'},timeout:20000,maxBuffer:16384});
    assert.equal(run.status,0,'actual client refused native HTTP');const text=String(run.stdout);for(const value of secrets)assert.ok(!text.includes(value));
    clientReceipt=JSON.parse(text);assert.equal(clientReceipt.scope,'terminal-control-client');
    for(const key of ['matchedOutput','inputSentOnce','resizeAck','disabledConfirmed','detachedConfirmed'])assert.equal(clientReceipt[key],true);
    for(const key of ['qualified','effectsVerified','uiVerified'])assert.equal(clientReceipt[key],false);
    assert.equal(hash(await readFile(client)),clientHash);const meta=await request(endpoint());assert.equal(meta.rows,36);assert.equal(meta.cols,120);
    const check=await attach(),readback=await until(check,'accepted=native-client-witness');
    assert.equal(readback.bytes.toString('utf8').split('accepted=native-client-witness').length-1,1);
    await request(endpoint('demo','/detach'),{body:{},headers:leaseHeaders(check)});
    witnessed.add('actual pinned Rust client all nine methods plus independent native geometry and child input witness');
  }
  stage='unchanged Go consumer';
  if(goClient){
    assert.ok(isAbsolute(goClient)&&!((await lstat(goClient)).isSymbolicLink()));assert.equal(hash(await readFile(goClient)),goHash);
    const result=join(root,'go-client-result.json');
    const run=spawnSync(goClient,['-test.run','^TestNativeTerminal375$','-test.v'],{env:{PATH:'',TERMINAL_TEST_ORIGIN:origin,TERMINAL_TEST_ADMIN_TOKEN:admin,
      TERMINAL_TEST_SERVICE:'demo',TERMINAL_TEST_INPUT:'unchanged-go-witness\n',TERMINAL_TEST_EXPECT_TEXT:'accepted=unchanged-go-witness',TERMINAL_TEST_RESULT:result},timeout:30000,maxBuffer:16384});
    assert.equal(run.status,0,'unchanged Go client refused native HTTP');for(const value of secrets)assert.ok(!String(run.stdout).includes(value)&&!String(run.stderr).includes(value));
    goReceipt=JSON.parse(await readFile(result,'utf8'));assert.equal(goReceipt.scope,'unchanged-go-terminal-client');
    for(const key of ['matchedOutput','inputSentOnce','resizeAck','disabledConfirmed','detachedConfirmed','readOnlyInitially','previewDoesNotEnable'])assert.equal(goReceipt[key],true);
    for(const key of ['qualified','effectsVerified','uiVerified'])assert.equal(goReceipt[key],false);
    assert.equal(hash(await readFile(goClient)),goHash);
    const check=await attach(),readback=await until(check,'accepted=unchanged-go-witness');
    assert.equal(readback.bytes.toString('utf8').split('accepted=unchanged-go-witness').length-1,1);
    await request(endpoint('demo','/detach'),{body:{},headers:leaseHeaders(check)});
    witnessed.add('unchanged Go API all nine methods and independent one-input child witness');
  }
  stage='full 48000-byte native HTTP input';
  const raw=await attach('raw');await until(raw,'v2-ready',{id:'raw'});const rc=await enable(raw,identity(admin),'raw');
  const bytes=Buffer.from(Array.from({length:48000},(_,i)=>i%251));
  const accepted=await request(endpoint('raw','/input'),{body:{dataBase64:bytes.toString('base64')},headers:controlHeaders(raw,rc.control)});
  assert.equal(accepted.accepted,true);assert.equal(accepted.byteLength,48000);
  await until(raw,'v2-received',{id:'raw'});assert.deepEqual(await receipt('raw'),bytes);
  await request(endpoint('raw','/input'),{body:{dataBase64:Buffer.alloc(48001).toString('base64')},headers:controlHeaders(raw,rc.control),status:400});
  witnessed.add('one 48000-byte HTTP request, independent exact child file receipt and oversize refusal');
  stage='history loss and cursor bounds';
  const view=await attach(),control=await enable(view);
  await request(endpoint('demo','/input'),{body:{dataBase64:Buffer.from('burst\n').toString('base64')},headers:controlHeaders(view,control.control)});
  const burst=await until(view,'end-burst');assert.equal(burst.page.gap,true);
  await request(endpoint('demo',`/output?after=${burst.page.latestSequence+1}`),{headers:leaseHeaders(view),status:400});
  await request(endpoint('demo','/output?after=0&after=0'),{headers:leaseHeaders(view),status:400});
  await request(endpoint('demo','/input'),{body:{dataBase64:'eA'},headers:controlHeaders(view,control.control),status:400});
  await request(endpoint('demo','/resize'),{body:{rows:0,cols:80},headers:controlHeaders(view,control.control),status:400});
  witnessed.add('explicit native output gap, future/duplicate cursor and malformed input/geometry refusals');
  stage='real HTTP backpressure quarantine';
  await request(endpoint('demo','/input'),{body:{dataBase64:Buffer.from('pause\n').toString('base64')},headers:controlHeaders(view,control.control)});
  await until(view,'paused');
  const uncertain={dataBase64:Buffer.alloc(48000,112).toString('base64')};
  await request(endpoint('demo','/input'),{body:uncertain,headers:controlHeaders(view,control.control),status:422});
  const checkpoint=hash(await readFile(join(work,'.service-lasso/native-state/state.json')));
  await request(endpoint('demo','/input'),{body:uncertain,headers:controlHeaders(view,control.control),status:403});
  await request(endpoint('demo','/input/preview'),{body:{},headers:leaseHeaders(view),status:403});
  assert.equal(hash(await readFile(join(work,'.service-lasso/native-state/state.json'))),checkpoint);
  const quarantined=await request(endpoint());assert.equal(quarantined.sessionId,view.sessionId);
  assert.equal(quarantined.availability.available,true);assert.equal(quarantined.inputAllowed,false);
  witnessed.add('real partial HTTP input quarantines further control without implicit restart or a second durable request');
  stage='source drift and actual launch binding';
  const source=join(catalog,'demo'),held=join(root,'held-demo');await rename(source,held);await mkdir(source);
  await writeFile(join(source,'service.json'),await readFile(join(held,'service.json')));
  await request(endpoint('demo','/output'),{headers:leaseHeaders(view),status:409});
  await rm(source,{recursive:true});await rename(held,source);await request(endpoint(),{status:409});
  await lifecycle('demo','restart');const fresh=await request(endpoint());assert.notEqual(fresh.sessionId,view.sessionId);
  await request(endpoint('demo','/output'),{headers:leaseHeaders(view),status:403});
  witnessed.add('same-byte source replacement cannot inherit grants or revive a tombstoned launch');
  stage='closed HTTP output drains after explicit stop and natural exit';
  for(const natural of [false,true]){
    if(natural)await lifecycle('demo','start');
    const viewer=await attach(),enabled=await enable(viewer);
    await request(endpoint('demo','/input'),{body:{dataBase64:Buffer.from(natural?'finish\n':'tail\n').toString('base64')},headers:controlHeaders(viewer,enabled.control)});
    const deadline=Date.now()+10000;
    if(!natural){
      while(true){try{await lstat(join(root,'demo-tail-ready'));break;}catch(error){if(error.code!=='ENOENT')throw error;}assert.ok(Date.now()<deadline);await delay(10);}
      // No intervening terminal read: stop owns and retains the actual final tail.
      await lifecycle('demo','stop');
    }
    let final;
    do{final=await output(viewer);if(final.page.closed&&final.bytes.includes(Buffer.from('private-final-tail-witness')))break;assert.ok(Date.now()<deadline);await delay(10);}while(true);
    assert.equal(final.page.closed,true);
    await request(endpoint('demo','/input'),{body:{dataBase64:'eA=='},headers:controlHeaders(viewer,enabled.control),status:403});
    await request(endpoint('demo','/detach'),{body:{},headers:leaseHeaders(viewer)});
  }
  witnessed.add('actual HTTP final native tail after explicit stop and natural exit, with closed input refusal');
  stage='actual pinned catalog Echo';
  if(catalogRequested){
    const installed=await lifecycle('echo-tui','install');assert.equal(installed.state.sha256,echoPin);assert.equal(installed.state.reused,false);
    const started=await lifecycle('echo-tui','start');assert.equal(started.state.healthy,true);
    const clients=[];
    if(client){
      const run=spawnSync(client,['control'],{env:{PATH:'',TERMINAL_TEST_ORIGIN:origin,TERMINAL_TEST_ADMIN_TOKEN:admin,TERMINAL_TEST_SERVICE:'echo-tui',TERMINAL_TEST_INPUT:'r',TERMINAL_TEST_EXPECT_TEXT:'Echo'},timeout:30000,maxBuffer:16384});
      assert.equal(run.status,0,'actual Rust catalog client refused');const value=JSON.parse(String(run.stdout));assert.equal(value.matchedOutput,true);assert.equal(value.uiVerified,false);clients.push(value);
    }
    if(goClient){
      const result=join(root,'go-catalog-result.json');const run=spawnSync(goClient,['-test.run','^TestNativeTerminal375$','-test.v'],{env:{PATH:'',TERMINAL_TEST_ORIGIN:origin,TERMINAL_TEST_ADMIN_TOKEN:admin,
        TERMINAL_TEST_SERVICE:'echo-tui',TERMINAL_TEST_INPUT:'r',TERMINAL_TEST_EXPECT_TEXT:'Echo',TERMINAL_TEST_RESULT:result},timeout:30000,maxBuffer:16384});
      assert.equal(run.status,0,'unchanged Go catalog client refused');const value=JSON.parse(await readFile(result,'utf8'));assert.equal(value.matchedOutput,true);assert.equal(value.uiVerified,false);clients.push(value);
    }
    const meta=await request(endpoint('echo-tui'));assert.equal(meta.rows,36);assert.equal(meta.cols,120);
    let keyboard=null;
    if(uiBundle){
      assert.ok(Number.isSafeInteger(started.state.pid)&&started.state.pid>1);
      const run=spawnSync('/usr/bin/python3',['-B',fileURLToPath(new URL('./terminal_catalog_ui.py',import.meta.url)),
        '--bundle',uiBundle,'--binary',uiBinary,'--scratch',join(root,'catalog-ui'),'--pid',String(started.state.pid)],
        {env:{PATH:'',TERMINAL_UI_TEST_ORIGIN:origin,TERMINAL_UI_TEST_ADMIN_TOKEN:admin},timeout:240000,maxBuffer:32768});
      assert.equal(run.status,0,'pinned catalog keyboard child refused');keyboard=JSON.parse(String(run.stdout));
      assert.equal(keyboard.qualified,false);assert.equal(keyboard.sameNativePidfdStayedLive,true);
      const after=await request(endpoint('echo-tui'));assert.equal(after.sessionId,meta.sessionId);assert.equal(after.availability.available,true);
      witnessed.add('pinned catalog Echo keyboard at80/120, same native session and held live native image');
    }
    const directories=[join(work,'.service-lasso/native-state/services/run/echo-tui')];let database,visits=0;
    while(directories.length){const folder=directories.shift();for(const entry of await readdir(folder,{withFileTypes:true})){
      assert.ok(++visits<=4096&&!entry.isSymbolicLink());const path=join(folder,entry.name);if(entry.isDirectory())directories.push(path);else if(entry.name==='echo.sqlite'){assert.equal(database,undefined);database=path;}
    }}
    assert.ok(database&&(await readFile(database)).subarray(0,16).equals(Buffer.from('SQLite format 3\0')));
    const identity=await lstat(database);await lifecycle('echo-tui','restart');const retained=await lstat(database);assert.equal(retained.ino,identity.ino);assert.equal(retained.dev,identity.dev);
    catalogReceipt={qualified:false,scope:'pinned-linux-x64-catalog-terminal',artifactSha256:echoPin,normalInstall:true,normalStart:true,coldWorkspace:true,clients,keyboard,sqlitePreservedAcrossRestart:true,uiVerified:false};
    witnessed.add('normal pinned catalog Echo install/start, consuming clients and preserved SQLite across real restart');
  }
  stage='ordinary state privacy';const state=await readFile(join(work,'.service-lasso/native-state/state.json'),'utf8');
  for(const value of [...secrets,'native-client-witness','private-final-tail-witness','ENABLE TERMINAL INPUT','terminal-plan-','terminal-confirm-','"leaseToken"','"controllerToken"'])assert.ok(!state.includes(value));
  witnessed.add('credentials, approval and terminal witness excluded from ordinary state');
  assert.equal(await owner.close(),true);owner=null;assert.deepEqual(await binaryPins(),pins);passed=true;
  console.log(JSON.stringify({qualified:false,scope:nativeOnly?'native-http-only':'native-http-and-pinned-client',nativeHTTP:true,
    client:clientReceipt,clientSource:client?clientSource:null,clientSha256:client?clientHash:null,checks:[...witnessed],binarySha256:pins,
    unchangedGo:goReceipt,goSource:goClient?goSource:null,goSha256:goClient?goHash:null,catalogEcho:catalogReceipt,expiryCrossing:false,uiVerified:false,hosted:false}));
}catch(error){console.error(JSON.stringify({error:'terminal_http_fixture_failed',stage,kind:error?.constructor?.name??'Error',retained:root}));process.exitCode=1;
}finally{if(owner){if(!await owner.close())passed=false;owner=null;}if(passed)await rm(root,{recursive:true});else console.error(JSON.stringify({retainedTerminalHttpFixture:root,stage}));}
