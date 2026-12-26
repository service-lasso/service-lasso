// Real loopback refusal, typed reference and isolated native supervisor.
import assert from 'node:assert/strict';
import {execFileSync,spawn} from 'node:child_process';
import {once} from 'node:events';
import {mkdir,mkdtemp,rm,writeFile} from 'node:fs/promises';
import {createServer} from 'node:net';
import {createServer as httpServer} from 'node:http';
import {tmpdir} from 'node:os';
import {dirname,join,resolve} from 'node:path';
import {createInterface} from 'node:readline';
import {waitForServiceReadiness} from '../../../dist/runtime/health/waitForReadiness.js';

const binary=resolve(process.argv[2]),bin=dirname(binary);
const tool=name=>join(bin,name+(process.platform==='win32'?'.exe':''));
const sentinel='private-variable-2493';
for (const [required,retries,attempts,selector,ready=false,file,httpTimeout] of [
  [true,1,1,null,false,null,180],[true,1,1,null,true,null,2000],
  [true,3,3],[false,3,1,null,true],[true,0,1],
  [true,3,1,' ${ HEALTH_VALUE } ',true],[true,3,1,'SERVICE_ID',true],
  [true,2,2,'BLANK'],[true,2,2,'AMBIENT_ONLY'],[false,3,1,'ABSENT',true],
  [true,2,1,null,true,'./runtime/ready'],[true,2,1,null,true,'${SERVICE_ROOT}/runtime/ready'],
  [true,2,2,null,false,'runtime/missing'],[false,2,1,null,true,'runtime/missing'],
]) {
  const root=await mkdtemp(join(tmpdir(),'native-readiness-'));
  let success=false;
  try {
    const workspace=join(root,'private'),catalog=join(root,'services'),serviceRoot=join(catalog,'demo');
    await mkdir(serviceRoot,{recursive:true});
    execFileSync(tool('state-fixture'),[workspace,'create'],{timeout:10000});
    const peer=createServer();
    peer.listen(0,'127.0.0.1');
    await once(peer,'listening');
    const {port}=peer.address();
    await new Promise(done=>peer.close(done));
    const manifest={id:'demo',name:'Test',executable:tool('lasso-process-fixture'),args:['sleep'],
      env:{HEALTH_VALUE:sentinel,BLANK:' \t '},ports:{service:port},
      healthchecks:[{...(selector?{type:'variable',variable:selector}:{id:'loopback',type:'tcp',host:'127.0.0.1',port}),
        interval:70,start_period:40,retries,required,timeout:100}]};
    if(file){
      const content='private-content-2494';
      await mkdir(join(serviceRoot,'runtime'));
      await writeFile(join(serviceRoot,'runtime/ready'),content);
      manifest.config={files:[{path:'runtime/ready',content}]};
      manifest.healthchecks=[{type:'file',file,required,retries,interval:70,start_period:40,timeout:100}];
    }
    let server;
    if(httpTimeout){
      manifest.args=['delayed-http',String(port)];
      manifest.healthchecks=[{type:'http',url:'http://127.0.0.1:'+port+'/health',required,
        interval:70,retries,start_period:350,timeout:httpTimeout}];
      server=httpServer((_req,res)=>setTimeout(()=>res.end(),700));
      server.listen(port,'127.0.0.1');
      await once(server,'listening');
    }
    const manifestPath=join(serviceRoot,'service.json');
    await writeFile(manifestPath,JSON.stringify(manifest));
    let reference;
    try {
      reference=await waitForServiceReadiness({manifest,serviceRoot,manifestPath});
    } finally {
      if(server) {
        server.closeAllConnections();
        await new Promise(done=>server.close(done));
      }
    }
    assert.equal(reference.attempts,attempts);
    assert.equal(reference.ready,ready);
    const child=spawn(binary,['supervise',workspace,catalog,tool('lasso-process-custodian')],
      {env:{PATH:'',AMBIENT_ONLY:sentinel},stdio:['pipe','pipe','inherit']});
    const exit=once(child,'exit'),lines=createInterface({input:child.stdout});
    const timer=setTimeout(()=>child.kill('SIGKILL'),15000);
    try {
      const receive=async()=>JSON.parse((await once(lines,'line',{signal:AbortSignal.timeout(8000)}))[0]);
      const {generation}=await receive();
      const started=performance.now();
      const reply=receive();
      child.stdin.write(JSON.stringify({action:'start',generation,serviceId:'demo'})+'\n');
      const result=await reply;
      assert.ok(!JSON.stringify(result).includes(sentinel),'raw variable exposed');
      assert.ok(!JSON.stringify(result).includes('private-content-2494'));
      assert.equal(result.ok,reference.ready,JSON.stringify({httpTimeout,result}));
      if(result.ok)assert.equal(result.result.healthy,true);
      else assert.match(result.error,/required health check failed/);
      assert.ok(performance.now()-started>=40+(attempts-1)*70);
    } finally {
      child.stdin.end();
      const [code]=await exit;
      clearTimeout(timer);
      lines.close();
      assert.equal(code,0);
    }
    success=true;
  } finally {
    if(success)await rm(root,{recursive:true,force:true});
    else console.error('Retained private readiness fixture',root);
  }
}
console.log('PASS delayed HTTP, ordered TCP, file and local variable readiness, optional failure and bounded retry parity');
