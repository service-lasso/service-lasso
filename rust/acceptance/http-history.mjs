// SPEC-2629 H1–H3. Only generated catalogs, disposable tokens and loopback owners.
import assert from 'node:assert/strict';
import {execFileSync} from 'node:child_process';
import {randomBytes} from 'node:crypto';
import {once} from 'node:events';
import {mkdir,mkdtemp,readFile,rm,unlink,writeFile} from 'node:fs/promises';
import {createServer} from 'node:net';
import {tmpdir} from 'node:os';
import {isAbsolute,join} from 'node:path';
import {fixture} from './http-fixtures.mjs';

process.umask(0o077);
const bin=process.argv[2];
const client=process.argv[3]??join(bin,'http-history-client');
const host=process.argv[4]??join(bin,'http-history-host');
assert.ok(isAbsolute(client)&&isAbsolute(host));
assert.ok(isAbsolute(bin));
const root=await mkdtemp(join(tmpdir(),'http-history-'));
const catalog=join(root,'catalog'),native=join(root,'native'),reference=join(root,'reference');
const token=()=>randomBytes(32).toString('hex'),admin=token(),observer=token();
const owners=[],counter=join(root,'count'),fail=join(root,'fail');
const path='/api/operator/v2/health-check-samples';
const query='?serviceId=web&serviceId=other';
let ok=false;
function start(command,args,env){
  const owner=fixture(command,args,env);
  owners.push(owner);
  return owner.ready;
}
async function request(origin,target,status=200,key=admin,method='GET'){
  const res=await fetch(origin+target,{method,redirect:'error',signal:AbortSignal.timeout(10000),
    headers:{'x-service-lasso-admin-token':key,...(method==='POST'?{'content-type':'application/json'}:{})},
    body:method==='POST'?JSON.stringify({confirm:true}):undefined});
  assert.equal(res.status,status,target);
  const raw=await res.text();
  for(const marker of [admin,observer,root])assert.ok(!raw.includes(marker));
  return JSON.parse(raw);
}
try{
  for(const dir of [catalog,native,reference])await mkdir(dir);
  const reserve=createServer(socket=>socket.destroy());
  reserve.listen(0,'127.0.0.1');await once(reserve,'listening');
  const port=reserve.address().port;
  await new Promise(resolve=>reserve.close(resolve));
  await writeFile(join(root,'generated-http-history'),'fixture');
  for(const id of ['web','other']){
    await mkdir(join(catalog,id));
    await writeFile(join(catalog,id,'service.json'),JSON.stringify({id,name:id,description:'Disposable',version:'1',
      executable:host,args:[String(port),root],
      ...(id==='web'?{ports:{service:port},healthchecks:[{id:'alive',type:'process'},
        {id:'web',type:'http',url:'http://127.0.0.1:${SERVICE_PORT}/health',expected_status:200}]}:{})}));
  }
  const env={PATH:'',HOME:root,USERPROFILE:root,SERVICE_LASSO_WORKSPACE_ROOT:reference};
  const api=await start(join(bin,'lasso-gateway'),[native,catalog,join(bin,'lasso-process-custodian'),join(bin,'lasso-api')],
    {...env,SERVICE_LASSO_API_TOKEN:admin,LASSO_OBSERVER_TOKEN:observer});
  const ref=await start(process.execPath,[join(import.meta.dirname,'http-reference.mjs'),reference,catalog],
    {...env,SERVICE_LASSO_LOCAL_ADMIN_TOKEN:admin});
  const expected=[{serviceId:'web',state:'configured',samples:[]},{serviceId:'other',state:'not_configured',samples:[]}];
  for(const origin of [api,ref]){
    for(const suffix of ['', '?serviceId=web&serviceId=w%65b','?serviceId=unknown','?other=web',
      '?serviceId=web&unused=1','?serviceId=..%2Fweb']){
      await request(origin,path+suffix,400);
    }
    const result=await request(origin,path+query);
    assert.equal(result.contractVersion,'service-lasso-operator.v2');
    assert.equal(result.data.windowSeconds,900);
    assert.deepEqual(result.data.rows,expected);
  }
  await request(api,path+query,401,token());
  const command=action=>request(api,'/api/services/web/'+action,200,admin,'POST');
  const history=async()=> (await request(api,path+query,200,observer)).data.rows;
  await command('start');
  for(const passed of [true,false]){
    if(!passed)await writeFile(fail,'fail');
    await request(api,'/api/dashboard/services');
    const count=await readFile(counter,'utf8');
    const rows=await history(),last=rows[0].samples.at(-1);
    assert.equal(last.passed,passed);
    assert.ok(last.durationMs>=10&&Number.isFinite(Date.parse(last.at)));
    assert.deepEqual(rows[1],expected[1]);
    const nonce=randomBytes(32).toString('hex');
    const output=execFileSync(client,[],{env:{FIXTURE_URL:api,FIXTURE_OBSERVER:observer,
      FIXTURE_CHALLENGE:nonce,EXPECTED:String(passed)},encoding:'utf8',timeout:15000});
    assert.equal(output,'verified '+nonce+'\n');
    assert.deepEqual(await history(),rows);
    assert.equal(await readFile(counter,'utf8'),count);
  }
  await command('stop');
  assert.deepEqual(await history(),expected);
  await unlink(fail);
  await command('start');
  assert.ok((await history())[0].samples.every(row=>row.passed));
  await command('stop');
  let connections=0;
  reserve.on('connection',()=>connections++);
  reserve.listen(port,'127.0.0.1');await once(reserve,'listening');
  try{assert.deepEqual(await history(),expected);assert.equal(connections,0);}
  finally{await new Promise(resolve=>reserve.close(resolve));}
  ok=true;
}finally{
  const exits=await Promise.allSettled(owners.map(async owner=>owner.close()));
  const clean=exits.every(r=>r.status==='fulfilled'&&r.value===true);
  if(ok&&clean)await rm(root,{recursive:true,force:true});
  else{console.error('Retained history fixture',root,{clean});if(ok)throw Error('unconfirmed shutdown');}
}
const challenge=process.env.LASSO_CLIENT_CHALLENGE;
if(challenge!==undefined)assert.match(challenge,/^[0-9a-f]{64}$/);
console.log(challenge?'http-history verified '+challenge:'http-history passed');
