// Real listeners; unavailable producers are failures of qualification, never zeros.
import assert from 'node:assert/strict';
import {randomBytes} from 'node:crypto';
import {mkdir,mkdtemp,writeFile,readFile,rm} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {join,isAbsolute} from 'node:path';
import {fileURLToPath} from 'node:url';
import {fixture} from './http-fixtures.mjs';
const bin=process.argv[2];assert.ok(bin&&isAbsolute(bin),'ABSOLUTE_BIN_DIR required');
const root=await mkdtemp(join(tmpdir(),'lasso-dashboard-reads-'));
const admin=randomBytes(32).toString('hex'),observer=randomBytes(32).toString('hex'),mcp=randomBytes(32).toString('hex');
const owners=[],passed=[],failures=[];let clean=true,native,reference;
const check=async(name,fn)=>{try{await fn();passed.push(name);}catch{failures.push(name);}};
async function launch(command,args,env){const owner=fixture(command,args,env);owners.push(owner);return{owner,api:await owner.ready};}
async function read(api,path,token=admin,method='GET',headers={}){
 const r=await fetch(api+path,{method,headers:{...(token?{authorization:'Bearer '+token}:{}),...headers},redirect:'error',signal:AbortSignal.timeout(10000)});
 const text=await r.text();for(const secret of [admin,observer,mcp,'fixture-private-credential',...(api===native?.api?[root]:[])])assert.ok(!text.includes(secret));
 return{status:r.status,body:JSON.parse(text)};
}
try{
 const catalog=join(root,'catalog'),work=join(root,'native');
 for(const directory of ['catalog','native','reference','home'])await mkdir(join(root,directory),{mode:0o700});
 const base={description:'Generated observability fixture',executable:join(bin,'lasso-process-fixture'),args:['sleep']};
 const manifests={demo:{...base,id:'demo',name:'Demo',ports:{service:3080},endpoints:[{id:'api',kind:'network',protocol:'http',port:{default:3081}},{id:'alias',kind:'url',target:'api'}],portmapping:{Service:'${SERVICE_PORT}','Extra TCP':'9443'},urls:[{label:'Docs',url:'https://example.test/demo'}],healthcheck:{type:'http',url:'http://127.0.0.1:${SERVICE_PORT}/health'}},empty:{...base,id:'empty',name:'Empty'}};
 for(const [id,value]of Object.entries(manifests)){await mkdir(join(catalog,id));await writeFile(join(catalog,id,'service.json'),JSON.stringify(value));}
 const env={PATH:'',HOME:join(root,'home'),USERPROFILE:join(root,'home'),SERVICE_LASSO_INSTANCE_REGISTRY_PATH:join(root,'instances.json'),SERVICE_LASSO_HOST_PORT_REGISTRY_PATH:join(root,'host-ports.json')};
 const identity={...env,SERVICE_LASSO_API_TOKEN:admin,LASSO_OBSERVER_TOKEN:observer,LASSO_MCP_READ_TOKEN:mcp};
 const args=[work,catalog,join(bin,'lasso-process-custodian'),join(bin,'lasso-api')];
 native=await launch(join(bin,'lasso-gateway'),args,identity);
 reference=await launch(process.execPath,[join(import.meta.dirname,'http-reference.mjs'),join(root,'reference'),catalog],{...env,SERVICE_LASSO_LOCAL_ADMIN_TOKEN:admin});
 for(const path of ['/api/network','/api/network?view=home'])await check('reference-native '+path,async()=>{
  const expected=await read(reference.api,path);assert.equal(expected.status,200);
  for(const token of [admin,observer]){const actual=await read(native.api,path,token);assert.equal(actual.status,200);assert.deepEqual(actual.body,expected.body);}
  assert.equal(expected.body.services.find(row=>row.serviceId==='empty').endpoints.length,0);
  assert.ok(expected.body.services.find(row=>row.serviceId==='demo').endpoints.length>=5);
 });
 await check('verified-current-owner-scope',async()=>{
  const actual=await read(native.api,'/api/runtime/instance?view=home',observer);assert.equal(actual.status,200);
  const value=actual.body;assert.equal(value.registry.scope,'current-supervisor');assert.equal(value.instance.apiUrl,native.api);
  assert.equal(value.instance.phase,'running');assert.ok(Number.isInteger(value.instance.pid)&&value.instance.pid>0);
  assert.equal(value.selection.classification,'selected');assert.equal(value.generations.activeGenerationId,value.instance.generationId);
  assert.equal(value.instance.workspaceRoot,null);assert.equal(value.instance.leaseExpiresAt,null);
  assert.ok(value.provenance.unavailable.includes('global-instance-registry'));
  const expected=await read(reference.api,'/api/runtime/instance');assert.equal(expected.status,200);
  for(const key of ['instance','registry','generations','selection'])assert.ok(Object.hasOwn(expected.body,key)&&Object.hasOwn(value,key));
 });
 await check('missing-metrics-and-inbox-are-explicitly-unavailable',async()=>{
  for(const path of ['/api/metrics','/api/operator/inbox/counts']){
   const expected=await read(reference.api,path);assert.equal(expected.status,200);
   for(const token of [admin,observer]){const actual=await read(native.api,path,token);assert.equal(actual.status,503);assert.equal(actual.body.source.available,false);assert.equal(actual.body.source.reason,'source_unavailable');assert.ok(!Object.hasOwn(actual.body,'services'));assert.ok(!Object.hasOwn(actual.body,'inbox'));}
  }
 });
 await check('empty-catalog-does-not-invent-producer-success',async()=>{
  const source=join(root,'empty-catalog'),workspace=join(root,'empty-native');await mkdir(source);await mkdir(workspace,{mode:0o700});
  const other=await launch(join(bin,'lasso-gateway'),[workspace,source,...args.slice(2)],identity);
  const state=join(workspace,'.service-lasso/native-state/state.json'),before=await readFile(state,'utf8');
  for(const path of ['/api/metrics','/api/operator/inbox/counts'])for(const token of [admin,observer]){
   const actual=await read(other.api,path,token);assert.equal(actual.status,503);assert.equal(actual.body.error,'observability_source_unavailable');assert.equal(actual.body.source.available,false);assert.equal(actual.body.source.reason,'source_unavailable');
   assert.ok(!Object.hasOwn(actual.body,'services'));assert.ok(!Object.hasOwn(actual.body,'inbox'));
  }
  assert.equal(await readFile(state,'utf8'),before,'unavailable producer reads must not initialize source');
 });
 await check('roles-origin-and-methods',async()=>{
  for(const path of ['/api/runtime/instance','/api/metrics','/api/network','/api/operator/inbox/counts']){
   assert.equal((await read(native.api,path,null)).status,401);assert.equal((await read(native.api,path,mcp)).status,401);
   assert.equal((await read(native.api,path,admin,'PUT')).status,405);
   assert.equal((await read(native.api,path,admin,'GET',{origin:'http://foreign.invalid'})).status,403);
  }
 });
 await check('restart-uses-a-new-real-owner-session',async()=>{
  const before=(await read(native.api,'/api/runtime/instance')).body.instance.instanceId;
  assert.equal(await native.owner.close(),true);owners.splice(owners.indexOf(native.owner),1);
  native=await launch(join(bin,'lasso-gateway'),args,identity);
  const after=(await read(native.api,'/api/runtime/instance')).body.instance.instanceId;assert.notEqual(after,before);
 });
 await check('private-url-source-is-refused-before-projection',async()=>{
  const unsafeCatalog=join(root,'unsafe-catalog'),unsafeWork=join(root,'unsafe-native');await mkdir(unsafeCatalog);await mkdir(unsafeWork,{mode:0o700});await mkdir(join(unsafeCatalog,'unsafe'));
  await writeFile(join(unsafeCatalog,'unsafe/service.json'),JSON.stringify({...base,id:'unsafe',name:'Unsafe',urls:[{label:'Endpoint',url:'https://user:fixture-private-credential@example.test/'}]}));
  const other=await launch(join(bin,'lasso-gateway'),[unsafeWork,unsafeCatalog,...args.slice(2)],identity);
  const result=await read(other.api,'/api/network');assert.equal(result.status,503);assert.equal(result.body.source.available,false);
 });
 await check('private-path-label-is-refused-before-projection',async()=>{
  const source=join(root,'path-catalog'),workspace=join(root,'path-native');await mkdir(source);await mkdir(workspace,{mode:0o700});await mkdir(join(source,'path'));
  const canary=join(root,'private-path-canary');
  await writeFile(join(source,'path/service.json'),JSON.stringify({...base,id:'path',name:'Path',endpoints:[{id:'endpoint',kind:'network',label:canary,port:{default:8080}}]}));
  const other=await launch(join(bin,'lasso-gateway'),[workspace,source,...args.slice(2)],identity);
  const result=await read(other.api,'/api/network');assert.equal(result.status,503);assert.equal(result.body.source.reason,'unsupported_network_source');assert.ok(!JSON.stringify(result.body).includes(canary));
 });
 await check('oversized-source-is-classified-without-losing-owner',async()=>{
  const source=join(root,'large-catalog'),workspace=join(root,'large-native');await mkdir(source);await mkdir(workspace,{mode:0o700});await mkdir(join(source,'large'));
  const endpoints=Array.from({length:218},(_,i)=>({id:'endpoint_'+i,label:'Endpoint '+i,kind:'network',protocol:'tcp',port:{default:10000+i}}));
  await writeFile(join(source,'large/service.json'),JSON.stringify({...base,id:'large',name:'Large',endpoints}));
  const other=await launch(join(bin,'lasso-gateway'),[workspace,source,...args.slice(2)],identity);
  const result=await read(other.api,'/api/network');assert.equal(result.status,503);assert.equal(result.body.source.reason,'projection_too_large');assert.equal(result.body.source.limitBytes,32768);
  assert.equal((await read(other.api,'/api/health',null)).status,200);
 });
 await check('actual-checked-in-catalog-network',async()=>{
  const source=fileURLToPath(new URL('../../services/',import.meta.url));
  const workspace=join(root,'catalog-native'),referenceWork=join(root,'catalog-reference');await mkdir(workspace,{mode:0o700});await mkdir(referenceWork,{mode:0o700});
  const actual=await launch(join(bin,'lasso-gateway'),[workspace,source,...args.slice(2)],identity);
  const expected=await launch(process.execPath,[join(import.meta.dirname,'http-reference.mjs'),referenceWork,source],{...env,SERVICE_LASSO_LOCAL_ADMIN_TOKEN:admin});
  const a=await read(actual.api,'/api/network'),b=await read(expected.api,'/api/network');
  assert.equal(a.status,200);assert.equal(b.status,200);assert.deepEqual(a.body,b.body);
  assert.ok(a.body.services.some(row=>row.serviceId==='@caddy'));assert.ok(a.body.services.some(row=>row.serviceId==='@traefik'));assert.ok(a.body.services.some(row=>row.serviceId==='openobserve'));
  assert.ok(Buffer.byteLength(JSON.stringify(a.body))<=32768);
 });
}catch{failures.push('fixture-startup-or-execution');}
finally{
 const closed=await Promise.allSettled(owners.map(owner=>owner.close()));
 if(closed.some(r=>r.status!=='fulfilled'||!r.value)){clean=false;failures.push('unconfirmed-shutdown');}
 if(clean&&failures.length===0)await rm(root,{recursive:true,force:true});else console.error('Retained owned dashboard-read fixture '+root);
}
console.log(JSON.stringify({suite:'dashboard-reads',ok:failures.length===0,qualified:false,passed,failures,outsideNativeProof:['native-lifetime-metrics','native-inbox-ledger','global-instance-registry','general-network-variable-resolution']}));
process.exitCode=Number(failures.length!==0);
