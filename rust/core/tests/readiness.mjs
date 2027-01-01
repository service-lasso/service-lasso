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
for (const [required,retries,attempts,httpTimeout,mode] of [[true,1,1,180,'delayed-http'],[true,1,1,2000,'delayed-http'],[true,1,1,650,'trickle-http'],[true,1,1,400,'never-http'],[true,1,1,400,'wrong-http'],[false,2,1,400,'never-http'],[true,2,2,180,'retry-http'],[true,3,3],[false,3,1],[true,0,1]]) {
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
      ports:{service:port},healthchecks:[{id:'loopback',type:'tcp',host:'127.0.0.1',port,
        interval:70,start_period:40,retries,required,timeout:100}]};
    let server;
    const sockets=new Set();
    let requests=0;
    if(httpTimeout){
      manifest.args=[mode,String(port),join(root,'requested')];
      manifest.healthchecks=[{type:'http',url:'http://127.0.0.1:'+port+'/health',required,
        interval:70,retries,start_period:350,timeout:httpTimeout}];
      if(mode==='trickle-http'){
        server=createServer(socket=>{
          sockets.add(socket); socket.on('close',()=>sockets.delete(socket));
          socket.once('data',()=>{
            const bytes=Buffer.from('HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n');
            let offset=0; const timer=setInterval(()=>{if(socket.destroyed||offset===bytes.length){clearInterval(timer);return;}socket.write(bytes.subarray(offset,++offset));},100);
            socket.on('close',()=>clearInterval(timer));
          });
        });
      } else {
        server=httpServer((_req,res)=>{
          if(mode==='delayed-http'||(mode==='retry-http'&&requests++===0))setTimeout(()=>res.end(),700);
          else if(mode==='retry-http')res.end();
          else if(mode==='wrong-http'){res.statusCode=503;res.end();}
        });
      }
      server.listen(port,'127.0.0.1');
      await once(server,'listening');
    }
    const manifestPath=join(serviceRoot,'service.json');
    await writeFile(manifestPath,JSON.stringify(manifest));
    let reference;
    try { reference=await waitForServiceReadiness({manifest,serviceRoot,manifestPath}); }
    finally { if(server){ for(const socket of sockets)socket.destroy(); server.closeAllConnections?.(); await new Promise(done=>server.close(done)); } }
    assert.equal(reference.attempts,attempts);
    assert.equal(reference.ready,httpTimeout ? !required || mode==='retry-http' || (mode==='delayed-http' && httpTimeout===2000) : !required);
    const child=spawn(binary,['supervise',workspace,catalog,tool('lasso-process-custodian')],
      {env:{PATH:'',...(process.platform==='win32'?{SystemRoot:process.env.SystemRoot}: {})},stdio:['pipe','pipe','inherit']});
    const exit=once(child,'exit'),lines=createInterface({input:child.stdout});
    const timer=setTimeout(()=>child.kill('SIGKILL'),15000);
    try {
      const receive=async()=>JSON.parse((await once(lines,'line',{signal:AbortSignal.timeout(8000)}))[0]);
      const {generation}=await receive();
      const started=performance.now();
      const reply=receive();
      child.stdin.write(JSON.stringify({action:'start',generation,serviceId:'demo'})+'\n');
      const result=await reply;
      assert.equal(result.ok,reference.ready);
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
console.log('PASS delayed HTTP and ordered TCP readiness parity');
