// Real unchanged 60s / 5m / 15m policies, in parallel in one generated owner.
import assert from 'node:assert/strict';
import {mkdtemp,mkdir,writeFile,readFile,rm} from 'node:fs/promises';
import {join,isAbsolute} from 'node:path';
import {tmpdir} from 'node:os';
import {randomBytes,createHash} from 'node:crypto';
import {setTimeout as delay} from 'node:timers/promises';
import {fixture} from './http-fixtures.mjs';
const bin=process.argv[2];assert.ok(bin&&isAbsolute(bin)&&process.platform==='linux');
const root=await mkdtemp(join(tmpdir(),'sl-terminal-expiry-')),work=join(root,'workspace'),services=join(root,'services');
const token=randomBytes(32).toString('hex');let owner,origin,passed=false,stage='prepare';
const hash=bytes=>createHash('sha256').update(bytes).digest('hex');
const path=(id,suffix='')=>`/api/operator/v2/services/${id}/terminal${suffix}`;
const viewerHeader=v=>({'x-service-lasso-terminal-viewer':v.leaseToken});
async function request(target,{body,headers={},status=200}={}){
 const response=await fetch(origin+target,{method:body===undefined?'GET':'POST',headers:{'x-service-lasso-admin-token':token,'content-type':'application/json',...headers},
  ...(body===undefined?{}:{body:JSON.stringify(body)}),signal:AbortSignal.timeout(15000)});
 assert.equal(response.status,status,'bounded expiry outcome');const value=await response.json();
 if(target.startsWith('/api/operator/v2/')){
  assert.equal(response.headers.get('cache-control'),'no-store');assert.equal(value.contractVersion,'service-lasso-operator.v2');
  return status===200?value.data:value.error;
 }return value;
}
const attach=id=>request(path(id,'/attach'),{body:{}});
const preview=(id,v)=>request(path(id,'/input/preview'),{body:{},headers:viewerHeader(v)});
const confirmation=p=>({planId:p.planId,confirmationId:p.confirmation.id,confirmationResponse:p.confirmation.phraseKey});
const enable=(id,v,p,status=200)=>request(path(id,'/input/enable'),{body:confirmation(p),headers:viewerHeader(v),status});
const checkpoint=async()=>hash(await readFile(join(work,'.service-lasso/native-state/state.json')));
async function after(expires){
 const remaining=Date.parse(expires)-Date.now();assert.ok(remaining<16*60*1000);
 if(remaining>0)await delay(remaining+200);
}
try{
 await mkdir(work,{mode:0o700});await mkdir(services);
 for(const id of ['preview','control','viewer']){
  await mkdir(join(services,id));await writeFile(join(services,id,'service.json'),JSON.stringify({id,name:id,executable:join(bin,'lasso-process-fixture'),args:['pty'],terminal:{enabled:true,rows:24,cols:80}}));
 }
 owner=fixture(join(bin,'lasso-gateway'),[work,services,join(bin,'lasso-process-custodian'),join(bin,'lasso-api')],{
  PATH:'',HOME:root,USERPROFILE:root,XDG_CONFIG_HOME:root,XDG_STATE_HOME:root,SERVICE_LASSO_API_TOKEN:token,LASSO_OBSERVER_TOKEN:randomBytes(32).toString('hex'),
  SERVICE_LASSO_INSTANCE_REGISTRY_PATH:join(root,'instances.json'),SERVICE_LASSO_HOST_PORT_REGISTRY_PATH:join(root,'ports.json'),
 });origin=await owner.ready;
 for(const id of ['preview','control','viewer'])await request(`/api/services/${id}/start`,{body:{confirm:true}});
 const vp=await attach('preview'),p=await preview('preview',vp);
 const vc=await attach('control'),pc=await preview('control',vc),control=await enable('control',vc,pc);
 const vv=await attach('viewer');
 console.log(JSON.stringify({stage:'waiting',scope:'actual-private-terminal-expiry',previewSeconds:60,controlSeconds:300,viewerSeconds:900,qualified:false}));
 stage='preview expiry';await after(p.expiresAt);let before=await checkpoint();
 const rejected=await enable('preview',vp,p,409);assert.ok(['confirmation_required','confirmation_expired'].includes(rejected.code));
 assert.equal(await checkpoint(),before);const fresh=await preview('preview',vp);assert.notEqual(fresh.planId,p.planId);
 await enable('preview',vp,fresh);await request(path('preview','/input/disable'),{body:{},headers:viewerHeader(vp)});
 console.log(JSON.stringify({stage:'preview expired',oldConfirmationDenied:true,freshExplicitConfirmationAccepted:true,qualified:false}));
 stage='controller expiry';await after(control.expiresAt);before=await checkpoint();
 await request(path('control','/input'),{body:{dataBase64:'eAo='},headers:{...viewerHeader(vc),'x-service-lasso-terminal-controller':control.controllerToken},status:403});
 assert.equal(await checkpoint(),before);const meta=await request(path('control'));assert.equal(meta.sessionId,vc.sessionId);assert.equal(meta.availability.available,true);
 await enable('control',vc,await preview('control',vc));await request(path('control','/input/disable'),{body:{},headers:viewerHeader(vc)});
 console.log(JSON.stringify({stage:'controller expired',inputDenied:true,sameNativeLaunch:true,freshExplicitControlAccepted:true,qualified:false}));
 stage='viewer expiry';await after(vv.expiresAt);before=await checkpoint();
 await request(path('viewer','/output?after=0'),{headers:viewerHeader(vv),status:403});assert.equal(await checkpoint(),before);
 const next=await attach('viewer');assert.equal(next.sessionId,vv.sessionId);assert.notEqual(next.leaseToken,vv.leaseToken);
 const live=await request(path('viewer'));assert.equal(live.availability.available,true);
 await request(path('viewer','/detach'),{body:{},headers:viewerHeader(next)});
 assert.equal(await owner.close(),true);owner=null;passed=true;
 console.log(JSON.stringify({qualified:false,scope:'actual-private-terminal-expiry',preview:true,controller:true,viewer:true,
  sameNativeLaunch:true,expiredRequestsLeaveStateUnchanged:true,idleDoesNotExpireV2Session:true,maxSessionWallClock:false,uiVerified:false,hosted:false}));
}catch(error){console.error(JSON.stringify({error:'terminal_expiry_fixture_failed',stage,kind:error?.constructor?.name??'Error',retained:root}));process.exitCode=1;
}finally{if(owner){if(!await owner.close())passed=false;}if(passed)await rm(root,{recursive:true});else console.error(JSON.stringify({retainedTerminalExpiryFixture:root,stage}));}
