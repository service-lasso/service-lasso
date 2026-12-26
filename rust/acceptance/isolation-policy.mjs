// #2544. Compare operator-visible policy on two disposable real listeners.
import assert from 'node:assert/strict';
import {randomBytes} from 'node:crypto';
import {mkdir,mkdtemp,rm,writeFile} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {join,isAbsolute} from 'node:path';
import {fixture} from './http-fixtures.mjs';
import {evaluateServiceIsolation} from '../../dist/runtime/isolation/evaluate.js';

const bin=process.argv[2];
assert.ok(bin && isAbsolute(bin));
const root=await mkdtemp(join(tmpdir(),'lasso-policy-'));
const admin=randomBytes(32).toString('hex'), children=[];
const catalog=join(root,'catalog'),home=join(root,'home');
const cases=[undefined,{}, {limits:{}}];
for(const mode of ['direct','compose-scripts'])
  for(const require of ['none','limits','dedicated-user','hardened'])
    for(const limits of [undefined,{cpuPercent:50,memoryMb:128,pids:5}])
      cases.push({mode,require,limits,workspace:['run','storage/cache']});
function launch(command,args,env){
  const owner=fixture(command,args,env);
  children.push(owner);
  return owner.ready;
}
async function read(origin,id){
  const response=await fetch(origin+'/api/dashboard/services/'+id,{
    headers:{'x-service-lasso-admin-token':admin},signal:AbortSignal.timeout(10000)});
  assert.equal(response.status,200);
  return (await response.json()).service.isolation;
}
try{
  for(const name of ['native','reference','catalog','home'])
    await mkdir(join(root,name),{mode:0o700});
  for(const [i,isolation] of cases.entries()){
    const id='demo'+i;
    await mkdir(join(catalog,id));
    await writeFile(join(catalog,id,'service.json'),JSON.stringify({
      id,name:id,description:'Disposable policy',version:'1',isolation,
      executable:join(bin,'lasso-process-fixture'),args:['sleep']}));
  }
  const env={...Object.fromEntries(['SystemRoot','WINDIR'].filter(k=>process.env[k]).map(k=>[k,process.env[k]])),
    PATH:'',HOME:home,USERPROFILE:home,SERVICE_LASSO_WORKSPACE_ROOT:join(root,'reference')};
  const native=await launch(join(bin,'lasso-gateway'),[join(root,'native'),catalog,
    join(bin,'lasso-process-custodian'),join(bin,'lasso-api')],
    {...env,SERVICE_LASSO_API_TOKEN:admin,LASSO_OBSERVER_TOKEN:randomBytes(32).toString('hex')});
  const reference=await launch(process.execPath,[join(import.meta.dirname,'http-reference.mjs'),
    join(root,'reference'),catalog],{...env,SERVICE_LASSO_LOCAL_ADMIN_TOKEN:admin});
  for(const [i,policy] of cases.entries()){
    const expected=JSON.parse(JSON.stringify(evaluateServiceIsolation(policy)));
    for(const server of [reference,native])
      assert.deepEqual(await read(server,'demo'+i),expected);
  }
}finally{
  const closed=await Promise.all(children.map(owner=>owner.close()));
  assert.ok(closed.every(Boolean),'unconfirmed fixture shutdown');
  await rm(root,{recursive:true,force:true});
}
console.log(JSON.stringify({policies:cases.length,readbacks:cases.length*2,closed:true}));
