import {mcpInfo} from './mcp-info.mjs';
// SPEC-2283 P1-P4. Partial public discovery evidence, never full auth parity.
import assert from 'node:assert/strict';
import {randomBytes} from 'node:crypto';
import {mkdir,mkdtemp,rm,writeFile} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {join,isAbsolute} from 'node:path';
import {fixture} from './http-fixtures.mjs';
const bin=process.argv[2];
assert.ok(bin&&isAbsolute(bin),'ABSOLUTE_BIN_DIR required');
const root=await mkdtemp(join(tmpdir(),'lasso-discovery-'));
const token=()=>randomBytes(32).toString('hex'),admin=token(),observer=token();
const scoped=Object.fromEntries(['READ','AUDIT','LOG','LIFECYCLE','CONFIG','RUNTIME','UPDATE'].map(name=>['LASSO_MCP_'+name+'_TOKEN',token()]));
const owners=[],passed=[],failures=[];
let clean=true,native;
const check=async(name,fn)=>{try{await fn();passed.push(name);}catch{failures.push(name);}};
async function launch(command,args,env){const owner=fixture(command,args,env);owners.push(owner);return owner.ready;}
async function request(api,path,identity,method='GET',headers={}){
  const response=await fetch(api+path,{method,headers:{...(identity?{'x-service-lasso-admin-token':identity}:{}),...headers},signal:AbortSignal.timeout(10000)});
  const text=await response.text();
  for(const hidden of [root,admin,observer,...Object.values(scoped)])assert.ok(!text.includes(hidden),'private metadata');
  return {status:response.status,body:JSON.parse(text),cache:response.headers.get('cache-control')};
}
try{
  const catalog=join(root,'catalog');
  for(const name of ['catalog','native','reference','home'])await mkdir(join(root,name),{mode:0o700});
  for(const id of ['demo','@demo','@java','echo-service']){
    await mkdir(join(catalog,id));
    await writeFile(join(catalog,id,'service.json'),JSON.stringify({id,name:id,description:'Disposable public discovery fixture',role:id.startsWith('@')?'provider':'service',enabled:id==='demo'||id==='echo-service',executable:join(bin,'lasso-process-fixture'),args:['sleep']}));
  }
  const env={...Object.fromEntries(['SystemRoot','WINDIR'].filter(k=>process.env[k]).map(k=>[k,process.env[k]])),PATH:'',HOME:join(root,'home'),USERPROFILE:join(root,'home'),SERVICE_LASSO_WORKSPACE_ROOT:join(root,'reference')};
  native=await launch(join(bin,'lasso-gateway'),[join(root,'native'),catalog,join(bin,'lasso-process-custodian'),join(bin,'lasso-api')],{...env,SERVICE_LASSO_API_TOKEN:admin,LASSO_OBSERVER_TOKEN:observer,...scoped});
  const reference=await launch(process.execPath,[join(import.meta.dirname,'http-reference.mjs'),join(root,'reference'),catalog],{...env,SERVICE_LASSO_LOCAL_ADMIN_TOKEN:admin});
  await check('capability-contract-and-public-catalog',async()=>{
    const [a,b]=await Promise.all([request(native,'/api/runtime/capabilities?unused=1'),request(reference,'/api/runtime/capabilities',admin)]);
    assert.equal(a.status,200);assert.equal(b.status,200);
    assert.equal(a.body.capabilities.api.contractVersion,b.body.capabilities.api.contractVersion);
    const baseline = a.body.capabilities.baseline;
    assert.deepEqual(baseline, b.body.capabilities.baseline);
    assert.equal(baseline.discoveredServiceCount, 4);
    assert.equal(baseline.defaultServiceIds.length, 12);
    assert.deepEqual(baseline.serviceRoles.filter(row => row.defaultBaseline).map(row => [row.id, row.enabled]),
      [['@java', false], ['echo-service', true]]);
    assert.equal(a.body.capabilities.api.endpointGroups.find(group=>group.id==='operator-mcp').mutating,true);
    const dependencies = result => result.body.capabilities.api.endpointGroups.filter(group => group.id === 'dependencies');
    assert.equal(a.body.capabilities.features.dependencyGraph, true);
    assert.deepEqual(dependencies(b), [{id:'dependencies',label:'Dependency graph',methods:['GET'],pathPrefix:'/api/dependencies',mutating:false}]);
    assert.deepEqual(dependencies(a), dependencies(b));
    assert.deepEqual(Object.keys(a.body.capabilities.features).sort(),Object.keys(b.body.capabilities.features).sort());
    for(const name of ['providerConnections','workflowFacade','updates','recovery','serviceFiles','lanBinding'])assert.equal(a.body.capabilities.features[name],false);
  });
  for(const [identity,label] of [[null,'anonymous'],[admin,'admin'],[observer,'observer']])await check('security-alias '+label,async()=>{
    const a=await request(native,'/api/runtime/security?unused=1',identity),b=await request(native,'/api/security',identity);
    assert.equal(a.status,200);assert.equal(b.status,200);assert.equal(a.cache,'no-store');assert.equal(b.cache,'no-store');
    assert.deepEqual(a.body,b.body.security);
    assert.equal(a.body.auth.actor.authenticated,identity!==null);
    assert.equal(a.body.auth.policy.trustProxyHeaders,false);
    assert.deepEqual(a.body.auth.policy.identityProviders,[]);
    if(identity===observer)assert.deepEqual(a.body.auth.actor.permissions,['workspace:read']);
  });
  for(const [name,identity] of Object.entries(scoped))await check('MCP-only identity '+name,async()=>{
    for(const path of ['/api/runtime/security','/api/security']){
      for(const headers of [{},{authorization:'Bearer '+identity}]){
        const result=await request(native,path,Object.keys(headers).length?null:identity,'GET',headers);
        assert.equal(result.status,200);const status=result.body.security??result.body;
        assert.equal(status.auth.actor.authenticated,false);assert.deepEqual(status.auth.actor.permissions,[]);
      }
    }
    assert.equal((await request(native,'/api/services',identity)).status,401);
    assert.equal((await request(native,'/api/services/demo/start',null,'POST',{authorization:'Bearer '+identity})).status,401);
  });
  await check('ambiguous-identity-before-public-projection',async()=>{
    for(const path of ['/api/runtime/security','/api/security','/api/runtime/capabilities']){
      assert.equal((await request(native,path,admin,'GET',{authorization:'Bearer '+observer})).status,401);
    }
  });
  await check('reference-admin-auth-wrapper',async()=>{
    const a=await request(native,'/api/runtime/security',admin),b=await request(reference,'/api/runtime/security',admin);
    assert.equal(b.status,200);assert.equal(a.body.auth.contractVersion,b.body.auth.contractVersion);assert.deepEqual(a.body.auth.actor,b.body.auth.actor);
  });
  await check('public-read-grants-no-mutation',async()=>{
    assert.equal((await request(native,'/api/services')).status,401);
    assert.equal((await request(native,'/api/services/demo/start',observer,'POST')).status,403);
  });
  for(const [path,method] of [['/api/runtime/auth/first-run','GET'],['/api/runtime/auth/first-run/acknowledge','POST']])await check('unavailable-provisioning '+method,async()=>{
    const result=await request(native,path,null,method);assert.equal(result.status,503);assert.equal(result.body.error,'first_run_vault_not_ready');assert.equal(result.body.firstRun,undefined);
  });
  await check('provider-header-spoof-grants-no-identity',async()=>{
    const headers={'x-service-lasso-trusted-ingress':'serviceadmin-loopback','x-service-lasso-user':'fixture-user','x-service-lasso-workspace':'fixture-workspace','x-service-lasso-roles':'owner','x-service-lasso-actor':'fixture-actor','x-service-lasso-proxy':'serviceadmin'};
    const result=await request(native,'/api/runtime/security',null,'GET',headers);
    assert.equal(result.status,401);assert.equal(result.body.error,'invalid_ingress');assert.equal((await request(native,'/api/services',null,'GET',headers)).status,401);
  });
  await check('foreign-origin-public-read-denied',async()=>assert.equal((await request(native,'/api/runtime/security',null,'GET',{origin:'https://foreign.invalid'})).status,403));
  await check('MCP HTTP discovery',()=>mcpInfo({root,bin,env,admin,observer,scoped,launch,request}));
}catch{failures.push('fixture-startup-or-execution');}
finally{
  for(const owner of owners.reverse())if(!await owner.close()){clean=false;failures.push('unconfirmed-shutdown');}
  if(clean)await rm(root,{recursive:true,force:true});else console.error('Unconfirmed fixture custody retained at '+root);
}
console.log(JSON.stringify({suite:'public-discovery',ok:failures.length===0,qualified:false,passed,failures,outsideNativeProof:['trusted-ingress-provider-login','broker-first-run-provisioning-acknowledgement']}));
process.exitCode=Number(failures.length!==0);
