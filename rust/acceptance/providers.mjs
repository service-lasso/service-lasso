// Controller-only discovery. The supervisor receives explicit executables and PATH="".
import assert from 'node:assert/strict';
import {spawn, execFileSync} from 'node:child_process';
import {mkdtemp, mkdir, writeFile, rm, realpath, access, readFile} from 'node:fs/promises';
import path from 'node:path';
import os from 'node:os';
import {createInterface} from 'node:readline';
import {createHash} from 'node:crypto';
import {fileURLToPath} from 'node:url';
import {readdir} from 'node:fs/promises';

const inventory = JSON.parse(await readFile(new URL('./provider-inventory.json',import.meta.url),'utf8'));
const servicesRoot = fileURLToPath(new URL('../../services/',import.meta.url));
const declarations = {};
for(const entry of await readdir(servicesRoot,{withFileTypes:true})) {
  if(!entry.isDirectory())continue;
  let service;
  try { service=JSON.parse(await readFile(path.join(servicesRoot,entry.name,'service.json'),'utf8')); }
  catch(error) { if(error.code==='ENOENT')continue;throw error; }
  declarations[service.id]=Object.fromEntries(inventory.fields.filter(key=>Object.hasOwn(service,key)).map(key=>[key,service[key]]));
}
function canonical(value) {
  if(Array.isArray(value))return value.map(canonical);
  if(value && typeof value==='object')return Object.fromEntries(Object.keys(value).sort().map(key=>[key,canonical(value[key])]));
  return value;
}
assert.equal(createHash('sha256').update(JSON.stringify(canonical(declarations))).digest('hex'),inventory.declarationsSha256,'provider inventory drift requires reviewed evidence update');
const bin = process.argv[2];
const focused = process.argv.slice(3).includes('--focused');
assert.ok(bin && path.isAbsolute(bin), 'ABSOLUTE_BIN_DIR required');
const suffix = process.platform === 'win32' ? '.exe' : '';
async function executable(name) {
  for (const directory of process.env.PATH.split(path.delimiter)) {
    const candidate = path.join(directory, name + suffix);
    try { await access(candidate); return await realpath(candidate); } catch {}
  }
  throw new Error(`required fixture runtime unavailable: ${name}`);
}
const root = await mkdtemp(path.join(os.tmpdir(), 'lasso-provider-'));
let child, exited, stopped = false;
async function bounded(promise, milliseconds, message) {
  let timer;
  try { return await Promise.race([promise,new Promise((_,reject)=>timer=setTimeout(()=>reject(new Error(message)),milliseconds))]); }
  finally {clearTimeout(timer)}
}
try {
  const workspace = path.join(root, 'workspace'), services = path.join(root, 'services');
  execFileSync(path.join(bin,'state-fixture'+suffix),[workspace,'create'],{timeout:10000});
  await mkdir(services);
  const node = await realpath(process.execPath), python = await executable(process.platform === 'win32' ? 'python' : 'python3');
  const java = await executable('java'), javac = await executable('javac');
  await writeFile(path.join(root, 'ProviderProof.java'), 'public class ProviderProof { public static void main(String[] args) throws Exception { System.out.println("PROVIDER="+System.getenv("MARKER")); Thread.sleep(60000); } }');
  execFileSync(javac, [path.join(root, 'ProviderProof.java')], {timeout:30000});
  const definitions = [
    ['@node', node, ['-e', 'console.log("PROVIDER="+process.env.MARKER);setInterval(()=>{},1000)']],
    ['@python', python, ['-u', '-c', 'import os,time;print("PROVIDER="+os.environ["MARKER"]);time.sleep(60)']],
    ['@java', java, ['-cp', root, 'ProviderProof']],
  ];
  async function put(id, manifest) {
    const directory = path.join(services,id); await mkdir(directory);
    await writeFile(path.join(directory,'service.json'),JSON.stringify({id,name:id,...manifest}));
  }
  for(const [id, executable, args] of definitions) {
    await put(id,{role:'provider',executable,args:['--invalid-provider-daemon-probe'],env:{MARKER:'inherited'}});
    await put('consumer-'+id.slice(1),{execservice:id,args,depend_on:[id],env:{MARKER:'consumer'}});
  }
  await put('missing',{execservice:'@missing',args:[]});
  await put('@broken',{role:'provider',executable:path.join(root,'missing-executable')});
  child = spawn(path.join(bin,'lasso-native'+suffix),['supervise',workspace,services,path.join(bin,'lasso-process-custodian'+suffix)],{
    env:{...Object.fromEntries(['SystemRoot','TEMP','TMP'].filter(k=>process.env[k]).map(k=>[k,process.env[k]])),PATH:''},stdio:['pipe','pipe','inherit'],
  });
  exited = new Promise(resolve=>{
    child.once('exit',(code,signal)=>resolve({code,signal}));
    child.once('error',error=>resolve({error}));
  });
  const lines = createInterface({input:child.stdout})[Symbol.asyncIterator]();
  async function next() {
    return bounded(Promise.race([
      lines.next().then(v=>{assert.ok(!v.done,'supervisor EOF');return JSON.parse(v.value)}),
      exited.then(result=>{throw new Error(`supervisor exited: ${JSON.stringify(result)}`)}),
    ]),10000,'bounded supervisor response timeout');
  }
  let generation=(await next()).generation;
  async function call(action,serviceId,expected=true) {
    child.stdin.write(JSON.stringify({action,serviceId,generation})+'\n');
    const result=await next();generation=result.generation;assert.equal(result.ok,expected,JSON.stringify(result));return result.result;
  }
  await call('start','missing',false);
  await call('configure','@broken',false);
  assert.equal((await call('status','@broken')).healthy,false);
  for(const [id] of definitions) {
    const consumer='consumer-'+id.slice(1);
    await call('start',consumer,false);
    assert.equal((await call('configure',id)).healthy,true);
    assert.equal((await call('start',consumer)).running,true);
    assert.equal((await call('status',id)).running,false);
    let output='';
    for(let attempt=0;attempt<100;attempt++) {
      output=(await call('logs',consumer)).stdout;
      if(output.includes('PROVIDER=consumer'))break;
      await new Promise(resolve=>setTimeout(resolve,30));
    }
    assert.match(output,/PROVIDER=consumer/,`missing consumer output for ${id}`);
    assert.equal((await call('stop',consumer)).running,false);
  }
  child.stdin.end();
  const outcome=await bounded(exited,10000,'supervisor teardown deadline');
  assert.equal(outcome.code,0,JSON.stringify(outcome));stopped=true;
  console.log(JSON.stringify({suite:'providers',ok:focused,focused,runtimes:definitions.map(([id])=>id),cases:['not-ready','unknown-provider','consumer-argv','environment-override','no-provider-daemon','owned-stop','no-path'],requiredRemainingIssues:inventory.requiredRemainingIssues}));
  if(!focused)process.exitCode=1;
 } finally {
  if(child && !stopped){
    child.stdin.end();
    try {await bounded(exited,10000,`teardown unconfirmed; retained ${root}`);}
    catch(error){console.error(error.message);process.exitCode=1;}
  }
  if(!child || child.exitCode!==null)await rm(root,{recursive:true,force:true});
  else throw new Error(`teardown unconfirmed; retained ${root}`);
}
