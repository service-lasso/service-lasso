// Exercise actual package entry points. Only the test driver requires Node.
import assert from 'node:assert/strict';
import {randomBytes} from 'node:crypto';
import {mkdtemp,mkdir,rm,writeFile,readFile} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {join,isAbsolute} from 'node:path';
import {setTimeout as delay} from 'node:timers/promises';
import * as core from '../../packages/core/index.js';

const bin=process.argv[2];
assert.ok(bin && isAbsolute(bin));
const root=await mkdtemp(join(tmpdir(),'lasso-embed-'));
const workspaceRoot=join(root,'work'),servicesRoot=join(root,'services');
const credential=()=>randomBytes(32).toString('hex');
const admin=credential(),observer=credential();
const options={native:{bin,admin,observer},workspaceRoot,servicesRoot};
let clean=false;
try {
  await mkdir(workspaceRoot,{mode:0o700});
  await mkdir(join(servicesRoot,'demo'),{recursive:true});
  await writeFile(join(servicesRoot,'demo/service.json'),JSON.stringify({
    id:'demo',name:'Demo',executable:join(bin,'lasso-process-fixture'),args:['tree','127.0.0.1:0']
  }));
  const sentinels=await core.serviceLassoSecretLeakSentinels();
  assert.ok(sentinels.length > 0);
  for (const {value} of sentinels) {
    assert.ok((await core.scanForSecretMaterial({value})).length);
    await assert.rejects(core.assertNoSecretMaterial({value}));
  }
  await assert.rejects(core.startApiServer({...options,host:'0.0.0.0'}),/Unsupported/);
  await assert.rejects(core.createRuntime({...options,native:{bin,admin,observer:admin}}),/Unsupported/);
  let previous;
  for (const name of ['startRuntimeApp','createRuntime','startApiServer']) {
    const result=await core[name](options);
    const server=result.apiServer??result;
    let pid,leaf;
    try {
      if (name!=='startApiServer') assert.equal(result.mode,'native');
      assert.equal(server.url,'http://127.0.0.1:'+server.port);
      assert.notEqual(server.ownerPid,process.pid);
      const call=async(path,status,token,method='GET',body)=>{
        const response=await fetch(server.url+path,{method,signal:AbortSignal.timeout(5000),
          headers:{...(token?{'x-service-lasso-admin-token':token}:{}),'content-type':'application/json'},
          body:body&&JSON.stringify(body)});
        assert.equal(response.status,status,path);
        return response.json();
      };
      await call('/api/services',401);
      if(previous) await call('/api/services',401,previous);
      await call('/api/services/demo/start',403,observer,'POST');
      const login=await call('/api/runtime/auth/local',200,null,'POST',{method:'token',token:admin});
      previous=login.session.token;
      assert.ok(previous && previous!==admin);
      await call('/api/services/demo/start',200,previous,'POST',{confirm:true});
      const data=await call('/api/services',200,previous);
      assert.equal(data.services[0].id,'demo');
      pid=data.services[0].lifecycle.pid;
      assert.ok(Number.isSafeInteger(pid) && pid>1);
      for(let attempt=0;attempt<100;attempt++) {
        const children=await readFile('/proc/'+pid+'/task/'+pid+'/children','utf8');
        if(children.trim()) { leaf=Number(children.trim()); break; }
        await delay(20);
      }
      assert.ok(Number.isSafeInteger(leaf) && leaf>1);
      for(const owned of [pid,leaf]) process.kill(owned,0);
      for(const secret of [previous,admin,observer]) assert.ok(!JSON.stringify(data).includes(secret));
      await core.assertNoSecretMaterial(data);
      assert.deepEqual(await core.scanForSecretMaterial(data),[]);
    } finally {
      await Promise.all([server.stop(),server.stop()]);
    }
    for(const owned of [pid,leaf]) assert.throws(()=>process.kill(owned,0),{code:'ESRCH'});
    await assert.rejects(fetch(server.url+'/api/services',{signal:AbortSignal.timeout(3000)}),TypeError);
  }
  // A valid state envelope with an invalid ledger fails after the ready line.
  const directory=join(workspaceRoot,'.service-lasso/native-state');
  const state=JSON.parse(await readFile(join(directory,'accepted.json'),'utf8'));
  state.documents['operator-operations-v1']='invalid';
  for(const file of ['accepted.json','state.json']) await writeFile(join(directory,file),JSON.stringify(state));
  await assert.rejects(core.startApiServer(options));
  clean=true;
} finally {
  if(clean) await rm(root,{recursive:true,force:true});
  else console.error('Retained failed native embedding trial', root);
}
console.log(JSON.stringify({ok:true,exports:Object.keys(core),launches:3,revokedAfterRestart:2,trial:process.argv[3]}));
