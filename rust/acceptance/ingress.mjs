// Closed viewer profile. The ephemeral authority exists only in this process.
import assert from 'node:assert/strict';
import {spawn} from 'node:child_process';
import {generateKeyPairSync, randomBytes, sign} from 'node:crypto';
import {mkdir,mkdtemp,rm,writeFile} from 'node:fs/promises';
import {request} from 'node:http';
import {tmpdir} from 'node:os';
import {isAbsolute,join} from 'node:path';
import {createInterface} from 'node:readline';
import {resolveRuntimeRequestAuth} from '../../dist/runtime/auth/request-policy.js';

const bin=process.argv[2];
assert.ok(bin && isAbsolute(bin) && process.platform==='linux');
const root=await mkdtemp(join(tmpdir(),'lasso-viewer-'));
const work=join(root,'workspace'),catalog=join(root,'catalog');
const {publicKey,privateKey}=generateKeyPairSync('ed25519');
const raw=Buffer.from(publicKey.export({format:'jwk'}).x,'base64url').toString('hex');
const admin=randomBytes(32).toString('hex'),observer=randomBytes(32).toString('hex');
const user='generated-viewer',workspace='generated-workspace',client='192.0.2.10';
const prefix='x-service-lasso-';
const bounded=async(promise,ms)=>{
  let timer;
  try{return await Promise.race([promise,new Promise(resolve=>{timer=setTimeout(()=>resolve(null),ms);})]);}
  finally{clearTimeout(timer);}
};
async function launch(enabled,trial){
  const child=spawn(join(bin,'lasso-gateway'),[work,catalog,join(bin,'lasso-process-custodian'),join(bin,'lasso-api')],
    {env:{PATH:'',SERVICE_LASSO_API_TOKEN:admin,LASSO_OBSERVER_TOKEN:observer,
      ...(enabled?{LASSO_VIEWER_INGRESS_PUBLIC_KEY:raw,LASSO_VIEWER_INGRESS_WORKSPACE:workspace}:{})},
      stdio:['pipe','pipe','inherit']});
  child.stdin.on('error',()=>{});
  const closed=new Promise(resolve=>child.once('close',(code,signal)=>resolve({code,signal})));
  const early=new Promise(resolve=>{child.once('exit',()=>resolve(null));child.once('error',()=>resolve(null));});
  const lines=createInterface({input:child.stdout});
  try{
    const line=await bounded(Promise.race([new Promise(r=>lines.once('line',r)),early]),15000);
    assert.ok(line);
    const {event,api,viewerChallenge}=JSON.parse(line);
    assert.equal(event,'ready');
    assert.match(api,/^http:\/\/127\.0\.0\.1:\d+$/);
    if(enabled)assert.match(viewerChallenge,/^[a-f0-9]{64}$/);
    else assert.equal(viewerChallenge,undefined);
    const call=(headers,target='/api/services',method='GET')=>new Promise((resolve,reject)=>{
      const req=request(api+target,{headers,method,agent:false,signal:AbortSignal.timeout(6000)},res=>{
        let data='';
        res.setEncoding('utf8');
        res.on('data',chunk=>{data+=chunk;if(data.length>65536)res.destroy(new Error('oversize'));});
        res.on('error',reject);
        res.on('end',()=>resolve({code:res.statusCode,data}));
      });
      req.on('error',reject);
      req.end();
    });
    await trial(call,viewerChallenge,new URL(api).host);
  }finally{
    child.stdin.end();
    const exit=await bounded(closed,10000);
    if(!exit){
      child.kill('SIGKILL');
      if(!await bounded(closed,2000)){child.stdout.destroy();child.stdin.destroy();child.unref();}
    }
    lines.close();
    assert.deepEqual(exit,{code:0,signal:null});
  }
}
let ok=false,previous;
try{
  await mkdir(work,{mode:0o700});
  await mkdir(join(catalog,'demo'),{recursive:true});
  await writeFile(join(catalog,'demo/service.json'),JSON.stringify({id:'demo',name:'Demo',executable:join(bin,'lasso-process-fixture'),args:['sleep']}));
  await launch(true,async(call,challenge,host)=>{
    function issue(ttl=20){
      const nonce=randomBytes(16).toString('hex'),expiry=String(Math.floor(Date.now()/1000)+ttl);
      const content=['service-lasso.viewer.v1',challenge,host,'GET','/api/services',user,workspace,client,'viewer',nonce,expiry].join('\n');
      const signature=sign(null,Buffer.from(content),privateKey).toString('hex');
      return Object.fromEntries(Object.entries({'internal-proxy':'serviceadmin',proxy:'serviceadmin','trusted-ingress':'serviceadmin-loopback',
        'client-address':client,user,actor:user,'zitadel-user-id':user,workspace,'workspace-id':workspace,roles:'viewer','zitadel-roles':'viewer',
        'ingress-nonce':nonce,'ingress-expires':expiry,'ingress-signature':signature}).map(([k,v])=>[prefix+k,v]));
    }
    const valid=issue();
    const reference=headers=>resolveRuntimeRequestAuth({socket:{remoteAddress:'127.0.0.1'},headers},{bindHost:'127.0.0.1',env:{},forceSso:true});
    const accepted=reference(valid);
    assert.equal(accepted.actor.actorId,user);
    assert.deepEqual(accepted.actor.roles,['viewer']);
    assert.ok(accepted.actor.permissions.includes('workspace:read'));
    const conflict={...issue(),[prefix+'actor']:'foreign'};
    assert.equal(reference(conflict).actor.authenticated,false);
    const pair=await Promise.all([call(valid),call(valid)]);
    assert.deepEqual(pair.map(r=>r.code).sort(),[200,401]);
    const response=pair.find(r=>r.code===200).data;
    assert.deepEqual(JSON.parse(response).services.map(s=>s.id),['demo']);
    for(const secret of [admin,observer,user,workspace,raw,valid[prefix+'ingress-signature']])assert.ok(!response.includes(secret));
    for(const headers of [issue(-1),issue(120),conflict,...Object.entries({
      'trusted-ingress':'wrong',actor:[user,user],roles:'owner','workspace-id':'foreign',
      'client-address':'192.0.2.11','ingress-signature':'0'.repeat(128),'admin-token':admin,
    }).map(([name,value])=>({...issue(),[prefix+name]:value}))])assert.equal((await call(headers)).code,401);
    for(const key of Object.keys(valid)){
      const headers=issue();delete headers[key];assert.equal((await call(headers)).code,401);
    }
    for(const target of ['/api/services?all=true','/api/dashboard','/api/mcp','/api/runtime/auth/local'])
      assert.equal((await call(issue(),target)).code,401);
    assert.equal((await call(issue(),'/api/services/demo/start','POST')).code,401);
    previous=issue();
  });
  await launch(true,async call=>assert.equal((await call(previous)).code,401));
  await launch(false,async call=>{
    assert.equal((await call(previous)).code,401);
    assert.equal((await call({[prefix+'admin-token']:admin})).code,200);
  });
  ok=true;
}finally{
  if(ok)await rm(root,{recursive:true,force:true});
  else console.error('Retained ingress evidence at',root);
}
console.log(JSON.stringify({ok,launches:3,viewer:true,simultaneousReplayDenied:true,expiredDenied:true,disabledByDefault:true}));
