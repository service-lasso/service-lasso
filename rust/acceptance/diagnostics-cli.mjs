// Generated Linux argv/response proof. No installed routing or live source capture.
import assert from 'node:assert/strict';
import {createHash,randomUUID} from 'node:crypto';
import {mkdtemp,mkdir,readFile,writeFile,readdir,lstat,rm} from 'node:fs/promises';
import {resolve,join,dirname} from 'node:path';
import {tmpdir} from 'node:os';
import {spawnSync} from 'node:child_process';
import {pathToFileURL} from 'node:url';

assert.equal(process.platform,'linux');assert.equal(process.argv.length,4);
const [native,cli]=process.argv.slice(2).map(p=>resolve(p));
const hash=raw=>createHash('sha256').update(raw).digest('hex');
const sourceRoot=resolve(import.meta.dirname,'../..'),referenceRoot=resolve(dirname(cli),'..');
const git=(...args)=>{const r=spawnSync('git',args,{cwd:sourceRoot,encoding:'utf8'});assert.equal(r.status,0,r.stderr);return r.stdout.trim();};
const sourceRevision=git('rev-parse','HEAD');assert.equal(git('status','--porcelain'),'');
const paths=['src/cli.ts','src/runtime/cli/diagnostics.ts','src/runtime/diagnostics/bundle.ts','src/runtime/config.ts','src/contracts/service-root.ts'];
const referenceSourceSha256=Object.fromEntries(await Promise.all(paths.map(async p=>[p,hash((await readFile(join(referenceRoot,p),'utf8')).replaceAll('\r\n','\n'))])));
const constants=await import(pathToFileURL(join(dirname(cli),'contracts/service-root.js')));
const pins={native:hash(await readFile(native)),cli:hash(await readFile(cli)),referenceLock:hash((await readFile(join(referenceRoot,'package-lock.json'),'utf8')).replaceAll('\r\n','\n'))};
const root=await mkdtemp(join(tmpdir(),'diagnostics-cli-')),secret=randomUUID();
const servicesRoot=join(root,'services'),workspaceRoot=join(root,'workspace');
const inventory=new Map(),requests=createHash('sha256');
let complete=false;

async function snapshot(path) {
 const rows=[];
 for(const name of (await readdir(path)).sort()) {
  const p=join(path,name),m=await lstat(p);assert(!m.isSymbolicLink());
  rows.push([name,m.dev,m.ino,m.mode,m.nlink,m.size,m.mtimeMs,m.ctimeMs,m.isDirectory()?await snapshot(p):hash(await readFile(p))]);
 }
 return rows;
}
function reference(args,environment={}) {
 const env={PATH:'',HOME:root,USERPROFILE:root};
 if(environment.servicesRoot!==undefined&&environment.servicesRoot!==null)env.SERVICE_LASSO_SERVICES_ROOT=environment.servicesRoot;
 if(environment.workspaceRoot!==undefined&&environment.workspaceRoot!==null)env.SERVICE_LASSO_WORKSPACE_ROOT=environment.workspaceRoot;
 const r=spawnSync(process.execPath,[cli,...args],{cwd:root,env,encoding:'utf8',timeout:30000,maxBuffer:2*1024*1024});
 assert.ifError(r.error);assert.equal(r.signal,null);return r;
}
function invoke(args,frame,code=0) {
 const input=typeof frame==='string'?frame:JSON.stringify(frame);requests.update(JSON.stringify(args)+'\n'+input+'\n');
 const r=spawnSync(native,args,{cwd:root,env:{PATH:'',HOME:root,USERPROFILE:root},input,encoding:'utf8',timeout:15000,maxBuffer:2*1024*1024});
 assert.ifError(r.error);assert.equal(r.signal,null);assert.equal(r.status,code,r.stderr);
 assert(!r.stdout.includes(secret)&&!r.stderr.includes(secret));
 if(code){assert.equal(r.stdout,'');assert.equal(r.stderr,'diagnostics preview unavailable\n');}
 else assert.equal(r.stderr,'');
 return r;
}
async function add(id,totals,large=false) {
 const directory=join(servicesRoot,id),logs=join(directory,'logs/runtime');await mkdir(logs,{recursive:true,mode:0o700});
 const env=large?Object.fromEntries(Array.from({length:512},(_,i)=>['A'.repeat(238)+i,secret])):(totals[0]?{Z_LAST:secret,ALPHA:secret}:{}),globalenv=totals[1]?{REGION:secret}:{};
 await writeFile(join(directory,'service.json'),JSON.stringify({id,name:id,description:'Generated service',executable:'unused',env,globalenv}),{mode:0o600});
 for(const [i,name]of ['service','stdout','stderr'].entries())if(totals[i])await writeFile(join(logs,name+'.log'),('token='+secret+'\r\n   \n').repeat(totals[i]),{mode:0o600});
 inventory.set(id,{id,root:directory,envKeys:Object.keys(env),globalenvKeys:Object.keys(globalenv),brokerPresent:false,commandRedacted:false,totals});
}
try {
 await mkdir(servicesRoot,{mode:0o700});await mkdir(join(root,'empty'),{mode:0o700});
 await add('@demo',[43,1,40]);await add('plain',[0,0,0]);
 const defaults={servicesRoot:constants.DEFAULT_SERVICES_ROOT,workspaceRoot:constants.DEFAULT_WORKSPACE_ROOT};
 const cases=[
  {tail:['--preview']},{tail:['baseline','--preview']},{tail:['plain','--preview']},{tail:['@demo','--preview']},
  {tail:['--dry-run']},{tail:['plain','--dry-run']},
  {tail:['--preview','--services-root','./services','--workspace-root','./workspace']},
  {tail:['--preview','--services-root',servicesRoot,'--workspace-root',workspaceRoot]},
  {tail:['--preview','--services-root','unused','--services-root','./services']},
  {tail:['--preview','--services-root',' \ufeffservices\ufeff ','--workspace-root',' \ufeffworkspace\ufeff ']},
  {tail:['--preview','--workspace-root','missing/../workspace']},
  {tail:['--preview'],environment:{servicesRoot:'./services',workspaceRoot:'./environment-work'}},
  {tail:['--preview','--workspace-root',' \ufeff '],environment:{workspaceRoot:'ignored-work'}},
  {tail:['--preview','--services-root',servicesRoot,'--workspace-root',workspaceRoot],unknownEnvironment:true},
  {tail:['--preview','--services-root',servicesRoot,'--workspace-root',workspaceRoot],unknownDefaults:true},
  {tail:['--preview','--workspace-root','--json']},
  {tail:Array(61).fill('--preview')},
  {tail:['--preview','--services-root','./empty']},
 ];
 let compared=0,jsonResponses=0,textResponses=0,lastFrame,lastArgs;
 for(const c of cases)for(const json of [false,true]) {
  const args=['diagnostics','bundle',...c.tail,...(json?['--json']:[])];
  const old=reference(args,c.environment);assert.equal(old.status,0,old.stderr);
  let data;try{data=JSON.parse(old.stdout);}catch{const observed=reference([...args,'--json'],c.environment);assert.equal(observed.status,0,observed.stderr);data=JSON.parse(observed.stdout);}
  const frame={binding:{cwd:root,defaults:c.unknownDefaults?null:defaults,environment:c.unknownEnvironment?null:{servicesRoot:c.environment?.servicesRoot??null,workspaceRoot:c.environment?.workspaceRoot??null}},
   metadata:{generatedAt:data.generatedAt,version:data.runtime.version,servicesRoot:data.runtime.servicesRoot,workspaceRoot:data.runtime.workspaceRoot,selected:data.scope.serviceId,services:data.services.map(row=>inventory.get(row.serviceId))}};
  const before=await snapshot(root);const now=invoke(args,frame);assert.equal(now.stdout,old.stdout,JSON.stringify(args));assert.deepEqual(await snapshot(root),before);
  compared++;if(old.stdout.startsWith('{'))jsonResponses++;else textResponses++;
  if(frame.metadata.services.length===2){lastFrame=frame;lastArgs=args;}
 }
 assert(lastFrame&&lastArgs);
 const badArgs=[[],['diagnostics'],['diagnostics','other'],['diagnostics','bundle'],['diagnostics','bundle','--json'],
  ...[['--preview','--services-root'],['--preview','--workspace-root'],['--preview','--services-root',''],['--preview','--unknown'],['--preview','--json=true'],['--preview','--'],['plain','--preview','extra'],['--preview','--output','target']].map(t=>['diagnostics','bundle',...t])];
 let parseRefusals=0,adapterOnlyRefusals=0;
 for(const args of badArgs){
  if(args.length){const old=reference(args);assert.equal(old.status,1);assert.equal(old.stdout,'');}
  invoke(args,lastFrame,1);if(args.length)parseRefusals++;else adapterOnlyRefusals++;
 }
 const negative=[];
 const change=fn=>{const frame=structuredClone(lastFrame);fn(frame);negative.push(frame);};
 change(f=>{f.metadata=null;});change(f=>{f.metadata.selected='plain';});change(f=>{f.metadata.servicesRoot='/wrong';});change(f=>{f.metadata.workspaceRoot='/wrong';});
 change(f=>{f.binding.environment=null;});change(f=>{f.binding.defaults=null;f.binding.environment={servicesRoot:null,workspaceRoot:null};});
 change(f=>{f.metadata.command=secret;});change(f=>{f.metadata.services[0].command=secret;});change(f=>{f.binding.environment.token=secret;});
 change(f=>{f.metadata.services[0].totals=[0,0,2**53];});
 change(f=>{f.metadata.services[0].envKeys=Array(513).fill('key');});
 change(f=>{f.metadata.services=Array.from({length:257},(_,i)=>({...f.metadata.services[0],id:'service'+i,root:join(f.metadata.servicesRoot,'service'+i)}));});change(f=>{f.metadata={profile:'native-current',unavailable:['legacyPaths','archivedLogs'],runtime:{serviceCount:2}};});
 // Ensure the unknown-environment/default controls actually need those facts.
 const implicit=['diagnostics','bundle','--preview','--json'];
 let observationRefusals=0;
 for(const frame of negative){invoke(implicit,frame,2);observationRefusals++;}
 for(const raw of [' '.repeat(1024*1024+1),'{}',JSON.stringify({...lastFrame,extra:secret}),JSON.stringify(lastFrame).replace('"metadata":','"metadata":null,"metadata":')]){invoke(implicit,raw,2);observationRefusals++;}
 for(const args of [['diagnostics','bundle',...Array(65).fill('--preview')],['diagnostics','bundle','--preview','x'.repeat(4097)],['diagnostics','bundle','--preview',...Array(5).fill(['--services-root','x'.repeat(4096)]).flat()]]){invoke(args,lastFrame,2);observationRefusals++;}
 const helper=`import os,subprocess,json,sys
native=sys.argv[1];args=json.loads(sys.argv[2]);data=sys.argv[3].encode();mode=sys.argv[4]
if mode=='utf8':
 p=subprocess.run([os.fsencode(native),b'diagnostics',b'bundle',b'--preview',bytes([255])],input=data,stdout=subprocess.PIPE,stderr=subprocess.PIPE,env={'PATH':''},timeout=15);out=p.stdout.decode()
else:
 r,w=os.pipe();os.close(r)
 try:p=subprocess.run([native,*args],input=data,stdout=w,stderr=subprocess.PIPE,env={'PATH':''},timeout=15)
 finally:os.close(w)
 out=''
print(json.dumps({'exit':p.returncode,'stdout':out,'stderr':p.stderr.decode()}))`;
 for(const mode of ['utf8','broken']){
  const r=spawnSync('/usr/bin/python3',['-B','-c',helper,native,JSON.stringify(lastArgs),JSON.stringify(lastFrame),mode],{env:{PATH:''},encoding:'utf8',timeout:30000,maxBuffer:65536});
  assert.ifError(r.error);assert.equal(r.status,0,r.stderr);assert.deepEqual(JSON.parse(r.stdout),{exit:2,stdout:'',stderr:'diagnostics preview unavailable\n'});
 }
 // Actual reference accepts this complete preview; the native emitted-response cap refuses it.
 for(let i=0;i<8;i++)await add('large'+i,[0,0,0],true);
 const largeReference=reference(implicit);assert.equal(largeReference.status,0,largeReference.stderr);
 const large=JSON.parse(largeReference.stdout);
 const largeFrame={binding:{cwd:root,defaults,environment:{servicesRoot:null,workspaceRoot:null}},metadata:{generatedAt:large.generatedAt,version:large.runtime.version,servicesRoot:large.runtime.servicesRoot,workspaceRoot:large.runtime.workspaceRoot,selected:large.scope.serviceId,services:large.services.map(row=>inventory.get(row.serviceId))}};
 assert(Buffer.byteLength(JSON.stringify(largeFrame))<1024*1024);
 const beforeLarge=await snapshot(root);invoke(implicit,largeFrame,2);assert.deepEqual(await snapshot(root),beforeLarge);
 assert.equal(hash(await readFile(native)),pins.native);assert.equal(hash(await readFile(cli)),pins.cli);
 for(const path of paths)assert.equal(hash((await readFile(join(referenceRoot,path),'utf8')).replaceAll('\r\n','\n')),referenceSourceSha256[path]);
 assert.equal(git('rev-parse','HEAD'),sourceRevision);assert.equal(git('status','--porcelain'),'');
 complete=true;
 console.log(JSON.stringify({classification:'generated-linux-diagnostics-invocation',sourceRevision,compared,jsonResponses,textResponses,parseRefusals,adapterOnlyRefusals,observationRefusals,validReferenceOutputQuotaRefusals:1,brokenOutputRefused:true,invalidUtf8ArgvRefused:true,pins,referenceSourceSha256,requestsSha256:requests.digest('hex'),nodeVersion:process.version,host:{platform:process.platform,arch:process.arch},nativeGeneratedStateUnchanged:true,metadataOnly:true,liveSourceCaptured:false,apiCalled:false,installedRouting:false,releaseAuthority:false,qualified:false}));
} finally {
 if(complete)await rm(root,{recursive:true});else console.error('Retained failed diagnostics CLI fixture',root);
}
