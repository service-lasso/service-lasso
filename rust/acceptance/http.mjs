// SPEC-2248 H1-H3 / #2263. Actual loopback listeners, generated inputs only.
import assert from 'node:assert/strict';
import {spawn} from 'node:child_process';
import {createHash,randomBytes} from 'node:crypto';
import {once} from 'node:events';
import {mkdir,mkdtemp,readFile,rm,writeFile} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {join,isAbsolute} from 'node:path';
import {createInterface} from 'node:readline';
const bin=process.argv[2];
assert.ok(bin&&isAbsolute(bin),'ABSOLUTE_BIN_DIR required');
assert.ok(process.argv.slice(3).every(arg=>arg==='--focused'),'unknown option');
const focused=process.argv.includes('--focused');
const root=await mkdtemp(join(tmpdir(),'lasso-http-'));
const credential=()=>randomBytes(32).toString('hex');
const admin=credential(),observer=credential(),children=[];
const passed=[],failures=[];
const outsideNativeProof=['reference-authentication-permissions','public-runtime-discovery-security','configuration','updates','diagnostics','trusted-ingress','subscription-streams','reconnect-resumption'];
let clean=true,nativeOrigin;
const check=async(name,fn)=>{try{await fn();passed.push(name);}catch{failures.push(name);}};
async function launch(command,args,env){
  const child=spawn(command,args,{env,stdio:['pipe','pipe','inherit']});
  child.stdin.on('error',()=>{});
  const done=new Promise(resolve=>{child.once('exit',(code,signal)=>resolve({code,signal}));child.once('error',()=>resolve({code:null,signal:'spawn-error'}));});
  children.push({child,done});
  const lines=createInterface({input:child.stdout});
  const [line]=await once(lines,'line',{signal:AbortSignal.timeout(20000)});
  return JSON.parse(line).api;
}
async function call(api,path,token=admin,method='GET',body,headers={}){
  const response=await fetch(api+path,{method,headers:{...(token?{'x-service-lasso-admin-token':token}:{}),...(body?{'content-type':'application/json'}:{}),...headers},body,signal:AbortSignal.timeout(10000)});
  const text=await response.text();
  for(const secret of [admin,observer,...(api===nativeOrigin?[root]:[])]) assert.ok(!text.includes(secret),'response privacy');
  return {status:response.status,body:JSON.parse(text)};
}
try{
  const catalog=join(root,'catalog');
  await mkdir(catalog);
  for(const id of ['demo','@demo']){
    await mkdir(join(catalog,id));
    await writeFile(join(catalog,id,'service.json'),JSON.stringify({id,name:id,description:'Disposable HTTP fixture',version:'1',executable:join(bin,'lasso-process-fixture'),args:['sleep']}));
  }
  for(const name of ['native','reference','home'])await mkdir(join(root,name),{mode:0o700});
  const hostEnv={...Object.fromEntries(['SystemRoot','WINDIR'].filter(k=>process.env[k]).map(k=>[k,process.env[k]])),PATH:'',HOME:join(root,'home'),USERPROFILE:join(root,'home'),SERVICE_LASSO_WORKSPACE_ROOT:join(root,'reference')};
  const native=await launch(join(bin,'lasso-gateway'),[join(root,'native'),catalog,join(bin,'lasso-process-custodian'),join(bin,'lasso-api')],{...hostEnv,SERVICE_LASSO_API_TOKEN:admin,LASSO_OBSERVER_TOKEN:observer});
  nativeOrigin=native;
  const reference=await launch(process.execPath,[join(import.meta.dirname,'http-reference.mjs'),join(root,'reference'),catalog],{...hostEnv,SERVICE_LASSO_LOCAL_ADMIN_TOKEN:admin});
  const summary=body=>({total:body.summary.servicesTotal,ids:body.summary.others.map(s=>s.id).sort()});
  const services=body=>body.services.map(s=>s.id).sort();
  const detail=body=>({id:body.service.id,name:body.service.name});
  for(const [path,project] of [['/api/dashboard',summary],['/api/dashboard?unused=1',summary],['/api/dashboard/services',services],['/api/dashboard/services?unused=1',services],['/api/dashboard/services/demo',detail],['/api/dashboard/services/d%65mo?unused=1',detail],['/api/dashboard/services/%40demo?unused=1',detail]]){
    await check('reference-native '+path,async()=>{
      const [a,b]=await Promise.all([call(native,path),call(reference,path)]);
      assert.equal(a.status,200);assert.equal(b.status,200);assert.deepEqual(project(a.body),project(b.body));
    });
  }
  await check('unknown-service',async()=>{for(const api of [native,reference])assert.equal((await call(api,'/api/dashboard/services/missing')).status,404);});
  await check('native-auth-required',async()=>{assert.equal((await call(native,'/api/dashboard',null)).status,401);assert.equal((await call(native,'/api/dashboard',credential())).status,401);});
  await check('native-observer-read',async()=>assert.equal((await call(native,'/api/dashboard',observer)).status,200));
  await check('native-observer-mutation-denied',async()=>assert.equal((await call(native,'/api/services/demo/start',observer,'POST','{"confirm":true}')).status,403));
  await check('native-ambiguous-identity',async()=>assert.equal((await call(native,'/api/dashboard',admin,'GET',undefined,{authorization:'Bearer '+observer})).status,401));
  await check('native-foreign-origin',async()=>assert.equal((await call(native,'/api/dashboard',admin,'GET',undefined,{origin:'https://foreign.invalid'})).status,403));
  await check('native-invalid-json',async()=>assert.equal((await call(native,'/api/services/demo/start',admin,'POST','{')).status,400));
  for(const id of ['%','%2F','%5c','%00','%ff'])await check('native-invalid-segment '+id,async()=>assert.equal((await call(native,'/api/dashboard/services/'+id)).status,400));
}catch{failures.push('fixture-startup-or-execution');}
finally{
  for(const {child,done} of children.reverse()){
    child.stdin.end();
    let timer;
    const result=await Promise.race([done,new Promise(resolve=>{timer=setTimeout(()=>resolve(null),10000);})]);clearTimeout(timer);
    if(!result||result.code!==0||result.signal!==null){
      clean=false;failures.push('unconfirmed-shutdown');
      if(!result)child.kill('SIGKILL');
    }
  }
  if(clean)await rm(root,{recursive:true,force:true});
  else console.error('Unconfirmed fixture custody retained at '+root);
}
const referenceDigest=createHash('sha256').update(await readFile(new URL('./reference.json',import.meta.url))).digest('hex');
const ok=failures.length===0;
console.log(JSON.stringify({suite:'http',focused,ok,qualified:ok&&!outsideNativeProof.length,referenceDigest,passed,failures,outsideNativeProof}));
process.exitCode=Number(!(ok&&(focused||outsideNativeProof.length===0)));
