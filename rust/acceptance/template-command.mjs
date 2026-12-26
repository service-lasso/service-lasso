// Generated Linux-only argv/text/JSON comparison, never installed routing.
import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {mkdtemp,mkdir,readFile,writeFile,readdir,lstat,rm,symlink,readlink} from 'node:fs/promises';
import {resolve,join,dirname} from 'node:path';
import {tmpdir} from 'node:os';
import {spawnSync} from 'node:child_process';
assert.equal(process.platform,'linux');
assert.equal(process.argv.length,5);
const [native,cli,catalog]=process.argv.slice(2).map(p=>resolve(p));
const hash=b=>createHash('sha256').update(b).digest('hex');
const pins=[hash(await readFile(native)),hash(await readFile(cli))];
const referenceRoot=resolve(dirname(cli),'..');
const sources=['src/cli.ts','src/runtime/cli/template.ts','src/runtime/template/upgrade-compatibility.ts','src/runtime/discovery/discoverServices.ts'];
const sourcePins=Object.fromEntries(await Promise.all(sources.map(async p=>[p,hash((await readFile(join(referenceRoot,p),'utf8')).replaceAll('\r\n','\n'))])));
const sourceRoot=resolve(import.meta.dirname,'../..');
const git=(...args)=>{const p=spawnSync('git',args,{cwd:sourceRoot,encoding:'utf8'});assert.equal(p.status,0);return p.stdout.trim();};
const sourceRevision=git('rev-parse','HEAD');assert.equal(git('status','--porcelain'),'');
const root=await mkdtemp(join(tmpdir(),'native-template-command-'));
let passed=false;
async function snapshot(path) {
 const out=[];
 for(const name of (await readdir(path)).sort()) {
  const file=join(path,name),m=await lstat(file);
  if(m.isSymbolicLink()){out.push([name,m.dev,m.ino,m.mode,m.size,m.mtimeMs,m.ctimeMs,await readlink(file)]);continue;}
  out.push([name,m.dev,m.ino,m.mode,m.size,m.mtimeMs,m.ctimeMs,m.isDirectory()?await snapshot(file):hash(await readFile(file))]);
 }
 return out;
}
try {
 for(const name of ['services','target','empty','blocked']) {
  const path=join(root,name);await mkdir(path,{mode:0o700});
  await writeFile(join(path,'DISCOVERY-QUALIFICATION'),'generated-manifest-discovery-v1\n');
  if(name==='empty')continue;
  if(name==='blocked') {
   const dir=join(path,'node-sample-service');await mkdir(dir,{mode:0o700});
   await writeFile(join(dir,'service.json'),await readFile(join(catalog,'node-sample-service','service.json')));continue;
  }
  for(const child of await readdir(catalog,{withFileTypes:true})) {
   if(!child.isDirectory()||child.name==='.service-lasso-removed')continue;
   const dir=join(path,child.name);await mkdir(dir,{mode:0o700});
   await writeFile(join(dir,'service.json'),await readFile(join(catalog,child.name,'service.json')));
  }
 }
 await symlink('services',join(root,'alias'));
 const before=await snapshot(root);
 const cases=[
  ['target'],['target','--json'],['empty'],['empty','--json'],['blocked'],['blocked','--json'],
  ['target','--core-services-root','empty'],['target','--core-services-root','empty','--json'],
  ['target','--core-services-root','empty','--core-services-root','services','--json'],
  ['target','--services-root','missing','--workspace-root','missing','--json'],
  ['target','--json','--json'],['./target','--core-services-root','./services'],['target','--services-root','--json'],['target','--workspace-root','--json'],[join(root,'target'),'--core-services-root',join(root,'services')],
  ['target','--core-services-root'],['target','--core-services-root',''],
  ['target','--core-services-root','--json'],['target','--workspace-root',''],
  ['target','--services-root'],['target','--json=true'],['target','--'],['target','extra'],
  ['target','--port','1234'],[''],['--json'],[],['missing','--json'],['missing/../target','--json'],['INVALID_ACTION','target'],
 ];
 let rendered=0,refusal=0,blocked=0;
 for(const tail of cases) {
  const args=tail[0]==='INVALID_ACTION'?['template','invalid',...tail.slice(1)]:['template','check-upgrade',...tail];
  const run=bin=>spawnSync(bin===native?bin:process.execPath,bin===native?args:[cli,...args],{
   cwd:root,env:{PATH:'',HOME:root,USERPROFILE:root,SERVICE_LASSO_SERVICES_ROOT:'must-not-select'},encoding:'utf8',timeout:30000,maxBuffer:4*1024*1024});
  const old=run(cli),now=run(native);
  assert(!old.error&&!now.error);assert.equal(old.signal,null);assert.equal(now.signal,null);
  assert.equal(now.status,old.status,JSON.stringify({args,old:old.stderr,now:now.stderr}));
  if(old.stdout) {
   assert.equal(now.stdout,old.stdout,JSON.stringify(args));rendered++;if(old.status!==0)blocked++;
  } else {assert.equal(now.stdout,'');refusal++;}
 }
 let nativeSafety=0;
 for(const target of ['services/../target','alias/../target']) {
  const args=['template','check-upgrade',target,'--json'];
  const old=spawnSync(process.execPath,[cli,...args],{cwd:root,env:{PATH:'',HOME:root},encoding:'utf8',timeout:30000,maxBuffer:4*1024*1024});
  const now=spawnSync(native,args,{cwd:root,env:{PATH:''},encoding:'utf8',timeout:10000,maxBuffer:4*1024*1024});
  assert(!old.error&&!now.error);assert.equal(old.signal,null);assert.equal(now.signal,null);
  assert.equal(old.status,0,old.stderr);assert(old.stdout);assert.equal(now.status,1);assert.equal(now.stdout,'');nativeSafety++;
 }
 assert.deepEqual(await snapshot(root),before);
 assert.deepEqual([hash(await readFile(native)),hash(await readFile(cli))],pins);
 assert.equal(blocked,2);
 assert.equal(git('rev-parse','HEAD'),sourceRevision);assert.equal(git('status','--porcelain'),'');
 for(const p of sources)assert.equal(hash((await readFile(join(referenceRoot,p),'utf8')).replaceAll('\r\n','\n')),sourcePins[p]);
 passed=true;
 console.log(JSON.stringify({classification:'generated-linux-template-command',sourceRevision,cases:cases.length,rendered,blocked,refusal,nativeSafety,nativeSha256:pins[0],referenceCliSha256:pins[1],referenceSourceSha256:sourcePins,nodeVersion:process.version,sourceStateUnchanged:true,installedRouting:false,runtimeAdmission:false}));
} finally {
 if(passed)await rm(root,{recursive:true});else console.error('Retained controlled template command fixture',root);
}
