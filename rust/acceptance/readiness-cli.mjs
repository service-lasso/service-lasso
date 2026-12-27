// Generated Linux argv/observation proof only. Native performs no ambient reads.
import assert from 'node:assert/strict';
import {mkdtemp,mkdir,writeFile,readFile,readdir,lstat,stat,rm} from 'node:fs/promises';
import {resolve,join} from 'node:path';
import {tmpdir} from 'node:os';
import {pathToFileURL} from 'node:url';
import {spawnSync} from 'node:child_process';
import {createHash} from 'node:crypto';
assert.equal(process.platform,'linux');assert.equal(process.argv.length,4);process.umask(0o077);
const [native,reference]=process.argv.slice(2).map(p=>resolve(p));
const source=resolve(import.meta.dirname,'../..'),cli=join(reference,'dist/cli.js');
const hash=b=>createHash('sha256').update(b).digest('hex');
const pins={native:hash(await readFile(native)),cli:hash(await readFile(cli)),readiness:hash(await readFile(join(reference,'dist/runtime/cli/readiness.js')))};
for(const name of ['src/cli.ts','src/runtime/cli/readiness.ts','src/contracts/service-root.ts'])assert.equal((await readFile(join(source,name),'utf8')).replaceAll('\r\n','\n'),(await readFile(join(reference,name),'utf8')).replaceAll('\r\n','\n'));
const {discoverServices}=await import(pathToFileURL(join(reference,'dist/runtime/discovery/discoverServices.js')));
const git=(...args)=>{const p=spawnSync('git',args,{cwd:source,encoding:'utf8'});assert.equal(p.status,0);return p.stdout.trim();};
const revision=git('rev-parse','HEAD');assert.equal(git('status','--porcelain'),'');
const root=await mkdtemp(join(tmpdir(),'readiness-adapter-'));await writeFile(join(root,'GENERATED-READINESS-FIXTURE'),'readiness-adapter-v1\n',{mode:0o600});
const home=join(root,'home');await mkdir(home,{mode:0o700});
const referenceEnv={PATH:'/usr/bin:/bin',HOME:home,LANG:'C',LC_ALL:'C',GIT_CONFIG_NOSYSTEM:'1',GIT_CONFIG_GLOBAL:'/dev/null',GIT_OPTIONAL_LOCKS:'0'};
function command(program,args,cwd,env=referenceEnv){const p=spawnSync(program,args,{cwd,env,encoding:'utf8',timeout:30000,maxBuffer:2*1024*1024});assert.ifError(p.error);assert.equal(p.signal,null);return p;}
function gitOutput(args,cwd){const p=command('git',args,cwd);return p.status===0?p.stdout.trim():null;}
function gitFacts(cwd){const root=gitOutput(['rev-parse','--show-toplevel'],cwd);return root?{kind:'observed',root,branch:gitOutput(['branch','--show-current'],root),upstream:gitOutput(['rev-parse','--abbrev-ref','--symbolic-full-name','@{u}'],root),head:gitOutput(['rev-parse','--short','HEAD'],root),status:gitOutput(['status','--porcelain'],root)}:{kind:'observed',root:null,branch:null,upstream:null,head:null,status:null};}
async function snapshot(base){let count=0,total=0;const rows=[];async function visit(path,relative,depth){assert(depth<=16);assert(++count<=4096);const m=await lstat(path,{bigint:true});assert(!m.isSymbolicLink());const row={path:relative,dev:String(m.dev),ino:String(m.ino),mode:String(m.mode),uid:String(m.uid),gid:String(m.gid),nlink:String(m.nlink),mtime:String(m.mtimeNs),ctime:String(m.ctimeNs)};if(m.isDirectory()){rows.push(row);for(const name of(await readdir(path)).sort())await visit(join(path,name),relative+'/'+name,depth+1);}else{assert(m.isFile());total+=Number(m.size);assert(total<=16*1024*1024);row.bytes=hash(await readFile(path));rows.push(row);}}await visit(base,'.',0);return rows;}
async function manifests(catalog,rows){await mkdir(catalog,{recursive:true,mode:0o700});for(const row of rows){const dir=join(catalog,row.id);await mkdir(dir,{mode:0o700});await writeFile(join(dir,'service.json'),JSON.stringify({id:row.id,name:row.id,description:'Generated readiness only',version:'1',executable:'/bin/false',...row}),{mode:0o600});}}
async function fixture(spec,index){const base=join(root,'case-'+index);await mkdir(base,{mode:0o700});const cwd=join(base,'cwd');await mkdir(cwd,{mode:0o700});const catalog=join(base,'catalog'),workspace=join(base,'workspace');
 if(spec.fileRoot)await writeFile(catalog,'regular file',{mode:0o600});else if(!spec.missing)await manifests(catalog,spec.services??[{id:'app'}]);
 await manifests(join(cwd,'services'),[{id:'fallback-service'}]);await manifests(join(cwd,'--json'),[{id:'option-value'}]);
 if(spec.malformed){const dir=join(catalog,'broken');await mkdir(dir);await writeFile(join(dir,'service.json'),'{broken',{mode:0o600});}
 if(spec.git){for(const args of [['init','-b','fixture'],['config','user.name','Generated Fixture'],['config','user.email','fixture@example.test'],['add','.'],['commit','-m','generated fixture']]){const p=command('git',args,cwd);assert.equal(p.status,0,p.stderr);}if(spec.dirty)await writeFile(join(cwd,'dirty-note'),'generated',{mode:0o600});}
 return {base,cwd,catalog,workspace,envServices:spec.noEnvironment?null:catalog,envWorkspace:spec.noEnvironment?null:workspace};}
async function facts(f,argv,generatedAt){let services,workspace;for(let i=2;i<argv.length;i++){if(argv[i]==='--services-root')services=argv[++i];else if(argv[i]==='--workspace-root')workspace=argv[++i];}
 const servicesRoot=resolve(f.cwd,(services??f.envServices??'./services').trim()||'./services');let discovery;
 const directory=await stat(servicesRoot).then(m=>m.isDirectory(),()=>false);
 if(!directory)discovery={kind:'missing'};else{try{const list=await discoverServices(servicesRoot);discovery={kind:'present',services:list.map(s=>({id:s.manifest.id,enabled:s.manifest.enabled!==false,provider:s.manifest.role==='provider',dependencies:s.manifest.depend_on??[]}))};}catch(error){discovery={kind:'failed',message:error.message};}}
 return {cwd:f.cwd,defaultServicesRoot:'./services',defaultWorkspaceRoot:'./workspace',servicesRootEnvironment:f.envServices,workspaceRootEnvironment:f.envWorkspace,generatedAt,discovery,git:gitFacts(f.cwd)};
}
const frames=createHash('sha256');let compared=0,optionsRefused=0,unavailableRefused=0;let complete=false,last;
function invoke(argv,input,cwd){const raw=JSON.stringify(input);frames.update(JSON.stringify(argv)+'\n'+raw+'\n');const p=spawnSync(native,argv,{cwd,input:raw,env:{PATH:''},encoding:'utf8',timeout:15000,maxBuffer:2*1024*1024});assert.ifError(p.error);assert.equal(p.signal,null);return p;}
try{
 const collation=['aB','Ab','a-b','A-b','@1','1a','a.b','a_b','ab',...Array.from({length:80},(_,i)=>'p'+(i%2?'A':'a')+String(i).padStart(2,'0'))];
 const cases=[{name:'ready',git:true},{name:'no-git'}, {name:'providers',git:true,services:[{id:'@node',role:'provider'},{id:'app-service',depend_on:['@node']}]},
  {name:'missing-providers',services:[{id:'app',depend_on:['a-a','a_a','@missing']}]},{name:'disabled-all',services:[{id:'disabled',enabled:false}]},
  {name:'disabled-provider',services:[{id:'@node',role:'provider',enabled:false},{id:'app',depend_on:['@node']}]},
  {name:'ignored-disabled-dependency',services:[{id:'disabled',enabled:false,depend_on:['@missing']},{id:'app'}]},
  {name:'dirty',git:true,dirty:true},{name:'dirty-disabled',git:true,dirty:true,services:[{id:'disabled',enabled:false},{id:'app'}]},
  {name:'empty',services:[]},{name:'missing-root',missing:true},{name:'file-root',fileRoot:true},{name:'malformed',malformed:true},
  {name:'defaults',noEnvironment:true},{name:'collation',services:collation.map(id=>({id,role:'provider'}))},
  ...['explicit','duplicate','option-looking','blank','parent','bom','duplicate-json'].map(words=>({name:words,words}))];
 for(let index=0;index<cases.length;index++){const spec=cases[index],f=await fixture(spec,index);for(const json of [false,true]){
  let argv=['readiness','gate'];
  if(spec.words==='explicit')argv.push('--services-root',f.catalog,'--workspace-root',f.workspace);
  if(spec.words==='duplicate')argv.push('--services-root',join(f.base,'missing'),'--workspace-root','first','--services-root',f.catalog,'--workspace-root',f.workspace);
  if(spec.words==='option-looking')argv.push('--services-root','--json');
  if(spec.words==='blank')argv.push('--services-root','\ufeff ','--workspace-root','   ');
  if(spec.words==='parent')argv.push('--services-root','nonexistent/../services');
  if(spec.words==='bom')argv.push('--services-root',' \ufeff'+f.catalog+'  ');
  if(spec.words==='duplicate-json'&&json)argv.push('--json');if(json)argv.push('--json');
  const env={...referenceEnv,...(f.envServices===null?{}:{SERVICE_LASSO_SERVICES_ROOT:f.envServices}),...(f.envWorkspace===null?{}:{SERVICE_LASSO_WORKSPACE_ROOT:f.envWorkspace})};
  const before=await snapshot(f.base),start=Date.now(),old=command(process.execPath,[cli,...argv],f.cwd,env),end=Date.now();assert([0,1].includes(old.status),old.stderr);assert.equal(old.stderr,'');
  let at=new Date().toISOString();if(json){const value=JSON.parse(old.stdout);assert(Date.parse(value.generatedAt)>=start&&Date.parse(value.generatedAt)<=end);at=value.generatedAt;}
  const input=await facts(f,argv,at),next=invoke(argv,input,f.cwd);assert.equal(next.status,old.status,spec.name+' '+next.stderr);assert.equal(next.stderr,'');assert.equal(next.stdout,old.stdout,spec.name);assert.deepEqual(await snapshot(f.base),before);compared++;last={f,argv,input};
 }}
 for(const argv of [['readiness'],['readiness','wrong'],['readiness','gate','--'],['readiness','gate','--help'],['readiness','gate','extra'],['readiness','gate','--json=true'],['readiness','gate','--services-root'],['readiness','gate','--services-root',''],['readiness','gate','--force'],['readiness','gate','--generation','x']]){
  const before=await snapshot(last.f.base),old=command(process.execPath,[cli,...argv],last.f.cwd,referenceEnv),next=invoke(argv,last.input,last.f.cwd);assert.equal(old.status,1);assert.equal(next.status,old.status);assert.equal(old.stdout,'');assert.equal(next.stdout,'');assert.equal(next.stderr,'readiness options invalid\n');assert.deepEqual(await snapshot(last.f.base),before);optionsRefused++;
 }
 for(const change of ['source','git','missing-environment','missing-clock','duplicate-id','dependencies','source-rows','unsafe-path','unknown-field','total-dependencies','required-provider-limit','output-json']){const input=structuredClone(last.input);
  if(change==='source')input.discovery={kind:'unavailable'};if(change==='git')input.git={kind:'unavailable'};
  if(change==='missing-environment')delete input.servicesRootEnvironment;if(change==='missing-clock')delete input.generatedAt;
  if(change==='duplicate-id')input.discovery={kind:'present',services:[{id:'app',enabled:true,provider:false,dependencies:[]},{id:'app',enabled:true,provider:false,dependencies:[]}]};
  if(change==='dependencies')input.discovery={kind:'present',services:[{id:'app',enabled:true,provider:false,dependencies:Array(257).fill('app')}]};
  if(change==='source-rows')input.discovery={kind:'present',services:Array.from({length:4097},(_,i)=>({id:'p'+i,enabled:true,provider:true,dependencies:[]}))};
  if(change==='total-dependencies')input.discovery={kind:'present',services:Array.from({length:257},(_,i)=>({id:'app'+i,enabled:true,provider:false,dependencies:Array(256).fill('absent')}))};
  if(change==='required-provider-limit'||change==='output-json')input.discovery={kind:'present',services:Array.from({length:change==='output-json'?32:33},(_,i)=>({id:'app'+i,enabled:true,provider:false,dependencies:Array.from({length:128},(_,j)=>'p'+String(i*128+j).padStart(4,'0')+'a'.repeat(95))}))};
  if(change==='unsafe-path')input.cwd='/generated/\x1bprivate';if(change==='unknown-field')input.readinessAuthority=true;
  const before=await snapshot(last.f.base),p=invoke(change==='output-json'?['readiness','gate','--json']:last.argv,input,last.f.cwd);assert.equal(p.status,2,change);assert.equal(p.stdout,'');assert.equal(p.stderr,'readiness observations unavailable\n');assert.deepEqual(await snapshot(last.f.base),before);unavailableRefused++;
 }
 const controls=JSON.stringify(last.input);frames.update('invalid-UTF8-and-broken-stdout\n'+controls+'\n');
 const helper=String.raw`import os,subprocess,sys
binary=os.fsencode(sys.argv[1]);data=sys.stdin.buffer.read()
p=subprocess.run([binary,b'readiness',b'gate',b'--services-root',b'\xffPRIVATE-ARGV'],input=data,env={'PATH':''},capture_output=True,timeout=15)
assert (p.returncode,p.stdout,p.stderr)==(1,b'',b'readiness options invalid\n')
r,w=os.pipe();os.close(r)
try:
 p=subprocess.run([binary,b'readiness',b'gate',b'--json'],input=data,env={'PATH':''},stdout=w,stderr=subprocess.PIPE,timeout=15)
 assert p.returncode==2 and p.stderr==b''
finally:os.close(w)
print('Closed readiness controls passed')`;
 const owned=spawnSync('python3',['-c',helper,native],{cwd:last.f.cwd,input:controls,encoding:'utf8',timeout:45000,maxBuffer:8192});assert.ifError(owned.error);assert.equal(owned.status,0,owned.stderr);assert.equal(owned.stdout,'Closed readiness controls passed\n');
 assert.equal(hash(await readFile(native)),pins.native);assert.equal(hash(await readFile(cli)),pins.cli);assert.equal(hash(await readFile(join(reference,'dist/runtime/cli/readiness.js'))),pins.readiness);assert.equal(git('rev-parse','HEAD'),revision);assert.equal(git('status','--porcelain'),'');
 console.log(JSON.stringify({sourceRevision:revision,host:{platform:process.platform,arch:process.arch,node:process.versions.node},pins,compared,optionsRefused,unavailableRefused,collationRows:collation.length,framesSha256:frames.digest('hex'),projectionOnly:true,generatedFactsOnly:true,nativeInvocation:true,nativeCommandExitMapping:true,staticOptionErrorText:true,invalidUtf8ArgvRefused:true,brokenStdoutRefused:true,clockObservation:'bounded reference timestamp for JSON; independent generated clock for text',liveObservation:false,readinessAuthority:false,installedDispatcher:false,productionAdmission:false}));complete=true;
}finally{if(complete)await rm(root,{recursive:true});else console.error('Retained generated readiness fixture',root);}
