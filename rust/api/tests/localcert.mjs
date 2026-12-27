import { setupStatus } from "./setup-status.mjs";
// Generated Linux-only stores, real SDK; no host trust changes.
import assert from 'node:assert/strict';
import {spawn, execFileSync} from 'node:child_process';
import {createHash, randomBytes, X509Certificate} from 'node:crypto';
import {once} from 'node:events';
import {mkdtemp, mkdir, copyFile, readFile, readdir, lstat, rm, writeFile} from 'node:fs/promises';
import {homedir} from 'node:os';
import {join, resolve} from 'node:path';
import {createInterface} from 'node:readline';
import {Client} from './evidence.mjs';
import {StreamableHTTPClientTransport} from '@modelcontextprotocol/sdk/client/streamableHttp.js';
assert.equal(process.platform,'linux'); assert.equal(process.arch,'x64');
const bin=resolve(process.argv[2]), python=resolve(process.argv[3]);
const root=await mkdtemp(join(homedir(),'sl-localcert-sdk-'));
const work=join(root,'work'), catalog=join(root,'catalog');
const key=()=>randomBytes(32).toString('hex'), admin=key(), config=key(), observer=key(), httpObserver=key();
const privateValues=[admin,config,observer,httpObserver];
const clean=value=>{const raw=JSON.stringify(value);for(const secret of privateValues)assert.ok(!raw.includes(secret),'private response');};
const hash=raw=>createHash('sha256').update(raw).digest('hex');
const pins={}; let completed=false, phase='prepare', invocation, data, setupReceipt;
async function snapshot(path){
 const rows=[];
 async function walk(p,rel){let st;try{st=await lstat(p);}catch(e){if(e.code==='ENOENT')return;throw e;}
 assert.ok(!st.isSymbolicLink(),'unexpected alias');
 rows.push([rel,st.mode,st.ino,st.size,st.mtimeMs,st.isFile()?hash(await readFile(p)):null]);
 if(st.isDirectory())for(const name of (await readdir(p)).sort())await walk(join(p,name),rel+'/'+name);
 }await walk(path,'');return rows;
}
const inventories=[];
async function inspect(endpoint){
 const reply=await fetch(new URL('/api/operator/v2/certificates',endpoint),{
  headers:{'x-service-lasso-admin-token':httpObserver},signal:AbortSignal.timeout(10000)});
 assert.equal(reply.status,200);
 const body=await reply.json();clean(body);
 assert.equal(body.contractVersion,'service-lasso-operator.v2');
 assert.ok(Math.abs(Date.parse(body.generatedAt)-Date.now())<15000);
 inventories.push(body);
}
async function verifyInventories(){
 assert.equal(inventories.length,2);
 for(const {generatedAt,data:visible} of inventories){
  const rows=[];
  for(const [kind,file] of [['leaf','mkcert.pem'],['authority','rootCA.pem']]){
   const cert=new X509Certificate(await readFile(join(data,file)));
   const days=Math.ceil((Date.parse(cert.validTo)-Date.parse(generatedAt))/86400000);
   assert.ok(days>30);
   const algorithm={rsa:'RSA',ec:'ECDSA'}[cert.publicKey.asymmetricKeyType];
   assert.ok(algorithm);
   rows.push({kind,status:'valid',days,algorithm});
  }
  assert.deepEqual(visible,{rows});
 }
}
async function session(run){
 const child=spawn(join(bin,'lasso-gateway'),[work,catalog,join(bin,'lasso-process-custodian'),join(bin,'lasso-api')],{cwd:root,env:{PATH:'',SERVICE_LASSO_API_TOKEN:admin,LASSO_MCP_CONFIG_TOKEN:config,LASSO_OBSERVER_TOKEN:httpObserver,LASSO_MCP_READ_TOKEN:observer},stdio:['pipe','pipe','pipe']});
 const exited=once(child,'exit');let stderr=''; child.stderr.on('data',b=>{stderr=(stderr+b).slice(-8192);});const clients=[];
 try{
 const [line]=await Promise.race([once(createInterface({input:child.stdout}),'line',{signal:AbortSignal.timeout(15000)}),exited.then(()=>{throw Error('gateway before ready');})]);
 const endpoint=new URL('/api/mcp',JSON.parse(line).api);assert.equal(endpoint.hostname,'127.0.0.1');
 async function connect(token){const c=new Client({name:'localcert-sdk-proof',version:'1'});clients.push(c);await c.connect(new StreamableHTTPClientTransport(endpoint,{requestInit:{headers:{authorization:'Bearer '+token}}}));return async(name,args,denied=false)=>{const response=await c.callTool({name:'service_lasso_'+name,arguments:args},undefined,{timeout:180000});clean(response);assert.equal(Boolean(response.isError),denied,name+' status');return response.structuredContent;};}
 await run(await connect(config),await connect(observer),endpoint);
 }finally{
 await Promise.allSettled(clients.map(c=>c.close()));child.stdin.end();const timer=setTimeout(()=>child.kill('SIGKILL'),15000);
 try{const [code,signal]=await exited;if(code!==0)await writeFile(join(root,'private-gateway-error.log'),stderr,{mode:0o600});assert.equal(signal,null,'forced gateway exit');assert.equal(code,0,'unclean gateway exit');}finally{clearTimeout(timer);}
 }
}
async function plan(call,name,args){const value=await call(name,{...args,confirmationTtlSeconds:120});assert.equal(value.status,'preflight');assert.equal(value.confirmation.status,'pending');assert.deepEqual(value.preflight.targets,['@localcert']);privateValues.push(value.confirmation.confirmationPhrase);const idempotencyKey=key();privateValues.push(idempotencyKey);return {...args,execute:true,confirmationId:value.confirmation.id,confirmationPhrase:value.confirmation.confirmationPhrase,idempotencyKey};}
try{
 await mkdir(work,{mode:0o700});
 for(const name of ['@localcert','@java']){await mkdir(join(catalog,name),{recursive:true,mode:0o700});const source=resolve('services',name,'service.json');pins[name]=hash(await readFile(source));await copyFile(source,join(catalog,name,'service.json'));}
 for(const name of ['lasso-gateway','lasso-api','lasso-process-custodian'])pins[name]=hash(await readFile(join(bin,name)));
 phase='install';
 await session(async(call,read,endpoint)=>{
  const args={serviceId:'@localcert'};
  await read('install_service',args,true);
  const install=await plan(call,'install_service',args);
  const uninstalled=await snapshot(join(work,'.service-lasso','native-state','services'));
  await call('install_service',{...install,confirmationPhrase:'wrong'},true);
  assert.deepEqual(await snapshot(join(work,'.service-lasso','native-state','services')),uninstalled);
  assert.equal((await call('install_service',install)).status,'succeeded');
  const artifacts=join(work,'.service-lasso','native-state','services','artifacts');
  const receipts=[];for(const name of await readdir(artifacts)){const path=join(artifacts,name);if((await lstat(path)).isDirectory())receipts.push(JSON.parse(await readFile(join(path,'receipt.json'),'utf8')));}
  assert.equal(receipts.length,1);const receipt=receipts[0];
  assert.equal(receipt.selection.service_id,'@localcert');
  assert.equal(receipt.sha256,'08c9cd0ac2565721c5e4cc1fa4e6397adcc2205a1807c3c4ba0f7e14c9605e46');
  assert.equal(hash(await readFile(join(receipt.root,'mkcert'))),'6d31c65b03972c6dc4a14ab429f2928300518b26503f58723e532d1b0a3bbb52');
  pins.archive=receipt.sha256;pins.mkcert=receipt.files.mkcert;
  phase='setup';const step={serviceId:'@localcert',stepId:'generate-key-cert'};
  invocation=await plan(call,'run_setup_step',step);
  const services=join(work,'.service-lasso','native-state','services');
  const before=await snapshot(services);
  await read('run_setup_step',step,true);
  await call('run_setup_step',{...invocation,stepId:'missing'},true);
  await call('run_setup_step',{...invocation,confirmationPhrase:'wrong'},true);
  await call('run_setup_step',{...invocation,stepId:'install-root-ca'},true);
  await call('run_setup_step',{...invocation,args:['-install']},true);
  // Audit facts are separate; service bytes and metadata must be unchanged.
  assert.deepEqual(await snapshot(services),before);
  assert.equal((await call('run_setup_step',invocation)).status,'succeeded');
  setupReceipt=await setupStatus(call,read,'@localcert');
  await inspect(endpoint);
 });
 phase='verify';
 const dirs=[];async function find(p){for(const name of await readdir(p)){const q=join(p,name),st=await lstat(q);if(st.isDirectory())await find(q);else if(name==='mkcert.pem')dirs.push(p);}}await find(work);assert.equal(dirs.length,1);data=dirs[0];
 execFileSync(python,['-B','-c','import sys; from pathlib import Path; from localcert_setup import verify; verify(Path(sys.argv[1]))',data],{env:{PATH:'',PYTHONPATH:resolve('rust/acceptance')},timeout:10000,stdio:'pipe'});
 const before=await snapshot(data);phase='replay';
 await session(async (call,read,endpoint)=>{
  await inspect(endpoint);
  await setupStatus(call,read,'@localcert',setupReceipt);
  assert.equal((await call('run_setup_step',invocation)).status,'replayed');
  await setupStatus(call,read,'@localcert',setupReceipt);
 });
 await verifyInventories();
 assert.deepEqual(await snapshot(data),before);
 for(const name of ['@localcert','@java'])assert.equal(hash(await readFile(join(catalog,name,'service.json'))),pins[name]);
 completed=true;console.log(JSON.stringify({qualified:false,suite:'localcert-sdk',pins,generatedStores:1,files:5,postrestartReplay:true,stableSetupOperation:true,certificateReads:2,trustInstall:false}));
} catch(error){console.error(JSON.stringify({suite:'localcert-sdk',phase,retainedRoot:root,pins,qualified:false}));throw error;
}finally{if(completed)await rm(root,{recursive:true});}
