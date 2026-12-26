// Real local owner and consuming clients; source oracle uses unchanged TS functions.
import assert from 'node:assert/strict';
import {spawnSync,execFileSync} from 'node:child_process';
import {mkdtemp,mkdir,writeFile,readFile,rm} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {join,isAbsolute} from 'node:path';
import {createServer} from 'node:net';
import {randomBytes,createHash} from 'node:crypto';
import {fixture} from './http-fixtures.mjs';
import {buildServiceNetwork} from '../../dist/runtime/operator/network.js';
import {buildEffectiveRouteMetadata} from '../../dist/runtime/operator/endpoints.js';
import {projectAdminNetwork,projectAdminRoutes} from '../../dist/server/operator-v2-admin-projections.js';
export async function run(bin,referenceCases,{onRunning}={}){
  assert.ok(onRunning===undefined||typeof onRunning==='function');
  assert.equal(process.platform,'linux','this generated native fixture is Linux scoped');
  const client=process.env.EXPLORER_RUST_CLIENT_PROBE,pin=process.env.EXPLORER_RUST_CLIENT_SHA256;
  assert.ok(client&&isAbsolute(client)&&/^[a-f0-9]{64}$/.test(pin??''),'actual pinned Explorer Client required');
  assert.equal(createHash('sha256').update(await readFile(client)).digest('hex'),pin);
  const root=await mkdtemp(join(tmpdir(),'lasso-operator-network-'));let owner,passed=false;const servers=[];
  const key=()=>randomBytes(32).toString('hex'),admin=key(),observer=key(),secrets=new Set([admin,observer]);
  const work=join(root,'workspace'),catalog=join(root,'catalog');
  try{
    await writeFile(join(root,'UPDATE-HTTP-FIXTURE'),'generated-update-http-v1'+String.fromCharCode(10));execFileSync(join(bin,'examples/update-http-fixture'),[work],{stdio:'inherit'});
    await mkdir(join(catalog,'api'),{recursive:true});
    const ports={};for(let i=0;i<30;i++){const server=createServer();await new Promise(r=>server.listen(0,'127.0.0.1',r));servers.push(server);ports['p'+String(i).padStart(2,'0')]=server.address().port;}
    const manifest={id:'api',name:'Generated network',executable:join(bin,'lasso-process-fixture'),args:['sleep'],ports};
    await writeFile(join(catalog,'api/service.json'),JSON.stringify(manifest));for(const server of servers)await new Promise(r=>server.close(r));
    owner=fixture(join(bin,'lasso-gateway'),[work,catalog,join(bin,'lasso-process-custodian'),join(bin,'lasso-api')],{PATH:'',SERVICE_LASSO_API_TOKEN:admin,LASSO_OBSERVER_TOKEN:observer});const origin=await owner.ready;
    const request=async(path,body,status=200,credential=admin)=>{
      const response=await fetch(origin+path,{method:body===undefined?'GET':'POST',headers:{'content-type':'application/json',...(credential?{'x-service-lasso-admin-token':credential}:{})},...(body===undefined?{}:{body:JSON.stringify(body)}),signal:AbortSignal.timeout(15000)});
      const raw=await response.text();assert.equal(response.status,status,path);if(path.startsWith('/api/operator/v2/'))assert.equal(response.headers.get('cache-control'),'no-store','operator errors and success must not cache');if(!path.startsWith('/api/runtime/auth/'))for(const secret of [root,...secrets])assert.ok(!raw.includes(secret));
      const value=JSON.parse(raw);if(status===200&&path.startsWith('/api/operator/v2/')){assert.equal(response.headers.get('cache-control'),'no-store');assert.equal(value.contractVersion,'service-lasso-operator.v2');return value.data;}return value;
    };
    const page=async(kind,credential=admin)=>{let cursor,scope,rows=[];do{
      const result=await request('/api/operator/v2/'+kind+'?limit=25'+(cursor?'&cursor='+encodeURIComponent(cursor):''),undefined,200,credential);assert.ok(result.rows.length<=25);assert.equal(result.truncated,false);
      const current=[result.snapshotId,result.sourceRevision,result.expiresAt];if(scope)assert.deepEqual(current,scope);else scope=current;rows.push(...result.rows);cursor=result.nextCursor;
    }while(cursor);assert.equal(new Set(rows.map(r=>r.rowId)).size,rows.length);return rows;};
    const expected=running=>{const service={manifest,serviceRoot:join(catalog,'api'),manifestPath:join(catalog,'api/service.json')};return {network:projectAdminNetwork(buildServiceNetwork(service,{},ports),{running,runtime:{ports:running?ports:{}}},0),routes:projectAdminRoutes(buildEffectiveRouteMetadata(service,ports),running,0)};};
    for(const kind of ['network','routes']){
      assert.deepEqual(await page(kind),expected(false)[kind]);await request('/api/operator/v2/'+kind+'?limit=25',undefined,401,null);
      for(const query of ['limit=0','limit=26','limit=1&limit=2','cursor=bad','unexpected=true'])await request('/api/operator/v2/'+kind+'?'+query,undefined,400);
    }
    const oversized=await fetch(origin+'/api/operator/v2/network',{method:'POST',headers:{'x-service-lasso-admin-token':admin},body:'x'.repeat(65537),signal:AbortSignal.timeout(15000)});assert.equal(oversized.status,413);assert.equal(oversized.headers.get('cache-control'),'no-store','Axum body extractor errors must not cache');await oversized.arrayBuffer();
    await request('/api/services/api/start',{confirm:true});const service=(await request('/api/services')).services.find(s=>s.id==='api');assert.equal(service.lifecycle.running,true);
    const snapshot=()=>readFile(join(work,'.service-lasso/native-state/state.json'),'utf8').then(JSON.parse);const before=(await snapshot()).documents['lifecycle-v1'].launches;
    for(const kind of ['network','routes']){
      assert.deepEqual(await page(kind),expected(true)[kind]);assert.deepEqual(await page(kind,observer),expected(true)[kind]);
      const probe=spawnSync(client,['explorer',kind],{env:{PATH:'',FLEET_TEST_ORIGIN:origin,FLEET_TEST_ADMIN_TOKEN:admin},encoding:'utf8',timeout:30000,maxBuffer:262144});assert.equal(probe.status,0,'actual Explorer Client '+kind);
      for(const secret of [root,...secrets])assert.ok(!probe.stdout.includes(secret)&&!probe.stderr.includes(secret));
      const value=JSON.parse(probe.stdout);assert.equal(value.explorer,kind);assert.equal(value.count,30);assert.equal(value.projectionOnly,true);assert.equal(value.effectsVerified,false);assert.equal(value.rows.length,30);
      assert.deepEqual(value.rows.map(r=>r.id),expected(true)[kind].map(r=>r.rowId));assert.ok(value.rows.every(r=>r.serviceId==='api'&&r.state===(kind==='network'?'allocated':'active')));
    }
    if(process.env.NETWORK_GO_OVERLAY){
      const result=join(root,'go-readers.json');
      const proof=spawnSync(process.env.NETWORK_GO_BINARY??'go',['test','-overlay',process.env.NETWORK_GO_OVERLAY,'./internal/api','-run','^TestNative2451NetworkReaders$','-count=1'],{cwd:process.env.NETWORK_GO_REFERENCE_ROOT,env:{PATH:process.env.PATH,HOME:process.env.HOME,GOCACHE:process.env.NETWORK_GO_CACHE,FLEET_TEST_ORIGIN:origin,FLEET_TEST_ADMIN_TOKEN:admin,NETWORK_GO_RESULT:result},encoding:'utf8',timeout:120000,maxBuffer:262144});
      assert.equal(proof.status,0,'actual unchanged Go readers: '+proof.stdout+proof.stderr);const receipt=JSON.parse(await readFile(result,'utf8'));assert.equal(receipt.unchangedGoReaders,true);assert.deepEqual(receipt.counts,{network:30,routes:30});assert.equal(receipt.effectsVerified,false);
      for(const kind of ['network','routes'])assert.deepEqual(receipt.rowIds[kind],expected(true)[kind].map(r=>r.rowId));
    }
    if(onRunning)await onRunning({origin,admin,observer});
    assert.deepEqual((await snapshot()).documents['lifecycle-v1'].launches,before);
    const first=await request('/api/operator/v2/network?limit=1');
    await request('/api/operator/v2/routes?limit=1&cursor='+encodeURIComponent(first.nextCursor),undefined,409);
    await request('/api/operator/v2/network?limit=1&cursor='+encodeURIComponent(first.nextCursor),undefined,409,observer);
    const login=async()=>{const session=(await request('/api/runtime/auth/local',{method:'token',token:admin},200,null)).session.token;secrets.add(session);return session;};const one=await login(),two=await login();
    const frozen=await request('/api/operator/v2/network?limit=1',undefined,200,one);
    await request('/api/operator/v2/network?limit=1&cursor='+encodeURIComponent(frozen.nextCursor),undefined,409,two);
    await request('/api/services/api/stop',{confirm:true});
    const continued=await request('/api/operator/v2/network?limit=25&cursor='+encodeURIComponent(frozen.nextCursor),undefined,200,one);assert.equal(continued.snapshotId,frozen.snapshotId);assert.ok(continued.rows.every(r=>r.allocated));assert.ok((await page('network')).every(r=>!r.allocated));
    await request('/api/runtime/auth/logout',{},200,one);await request('/api/operator/v2/network?limit=25&cursor='+encodeURIComponent(frozen.nextCursor),undefined,401,one);
    const stale=await request('/api/operator/v2/network?limit=1');
    assert.equal(await owner.close(),true);owner=null;
    owner=fixture(join(bin,'lasso-gateway'),[work,catalog,join(bin,'lasso-process-custodian'),join(bin,'lasso-api')],{PATH:'',SERVICE_LASSO_API_TOKEN:admin,LASSO_OBSERVER_TOKEN:observer});
    const restarted=await owner.ready;
    const staleResponse=await fetch(restarted+'/api/operator/v2/network?limit=25&cursor='+encodeURIComponent(stale.nextCursor),{headers:{'x-service-lasso-admin-token':admin},signal:AbortSignal.timeout(15000)});assert.equal(staleResponse.status,409,'cursor cannot cross owner restart');assert.equal(staleResponse.headers.get('cache-control'),'no-store');
    const fresh=await fetch(restarted+'/api/operator/v2/network?limit=25',{headers:{'x-service-lasso-admin-token':admin},signal:AbortSignal.timeout(15000)});assert.equal(fresh.status,200);assert.ok((await fresh.json()).data.rows.every(r=>!r.allocated));
    assert.equal(await owner.close(),true);owner=null;
    await writeFile(join(catalog,'api/service.json'),JSON.stringify({...manifest,urls:[{label:'Unresolved',url:'http://127.0.0.1:${UNRESOLVED}/'}]}));
    owner=fixture(join(bin,'lasso-gateway'),[work,catalog,join(bin,'lasso-process-custodian'),join(bin,'lasso-api')],{PATH:'',SERVICE_LASSO_API_TOKEN:admin,LASSO_OBSERVER_TOKEN:observer});const unsupported=await owner.ready;
    const denied=await fetch(unsupported+'/api/operator/v2/network?limit=25',{headers:{'x-service-lasso-admin-token':admin},signal:AbortSignal.timeout(15000)});assert.equal(denied.status,503,'unresolved source must not become an empty successful collection');assert.equal(denied.headers.get('cache-control'),'no-store');const denial=await denied.text();assert.ok(!denial.includes(root)&&!denial.includes('UNRESOLVED'));
    assert.equal(await owner.close(),true);owner=null;
    await rm(join(catalog,'api'),{recursive:true});
    owner=fixture(join(bin,'lasso-gateway'),[work,catalog,join(bin,'lasso-process-custodian'),join(bin,'lasso-api')],{PATH:'',SERVICE_LASSO_API_TOKEN:admin,LASSO_OBSERVER_TOKEN:observer});const empty=await owner.ready;
    for(const kind of ['network','routes']){const response=await fetch(empty+'/api/operator/v2/'+kind+'?limit=25',{headers:{'x-service-lasso-admin-token':admin},signal:AbortSignal.timeout(15000)});assert.equal(response.status,200);const value=(await response.json()).data;assert.deepEqual(value.rows,[]);assert.equal(value.nextCursor,null);}
    assert.equal(await owner.close(),true);owner=null;passed=true;
    console.log(JSON.stringify({ok:true,scope:'native-operator-network-routes-and-actual-client',referenceCases,rows:30,unchangedGoReaders:!!process.env.NETWORK_GO_OVERLAY,proved:['actual owned allocations match reference projection','route intent remains separate from health','actual Rust Client complete two-page collections','actor role route scope, frozen source and revoked session','reads preserve process launch count','owner restart refuses stale traversal','unresolved source refuses, empty source remains empty'],limits:['generated local native owner','allocated does not imply listening','public URL/proxy health and general resolver remain #2157/#2267']}));
  }finally{
    for(const server of servers)if(server.listening)await new Promise(r=>server.close(r));
    if(owner)assert.equal(await owner.close(),true);
    if(passed)await rm(root,{recursive:true,force:true});else console.error('Retained owned network fixture '+root);
  }
}
