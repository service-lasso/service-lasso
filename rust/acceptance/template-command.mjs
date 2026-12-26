// Generated Linux-only argv/text/JSON comparison, never installed routing.
import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {mkdtemp,mkdir,readFile,writeFile,readdir,lstat,rm} from 'node:fs/promises';
import {resolve,join} from 'node:path';
import {tmpdir} from 'node:os';
import {spawnSync} from 'node:child_process';
assert.equal(process.platform,'linux');
assert.equal(process.argv.length,5);
const [native,cli,catalog]=process.argv.slice(2).map(p=>resolve(p));
const hash=b=>createHash('sha256').update(b).digest('hex');
const pins=[hash(await readFile(native)),hash(await readFile(cli))];
const root=await mkdtemp(join(tmpdir(),'native-template-command-'));
let passed=false;
async function snapshot(path) {
 const out=[];
 for(const name of (await readdir(path)).sort()) {
  const file=join(path,name),m=await lstat(file);
  assert(!m.isSymbolicLink());
  out.push([name,m.dev,m.ino,m.mode,m.size,m.mtimeMs,m.ctimeMs,m.isDirectory()?await snapshot(file):hash(await readFile(file))]);
 }
 return out;
}
try {
 for(const name of ['services','target','empty']) {
  const path=join(root,name);await mkdir(path,{mode:0o700});
  await writeFile(join(path,'DISCOVERY-QUALIFICATION'),'generated-manifest-discovery-v1\n');
  if(name==='empty')continue;
  for(const child of await readdir(catalog,{withFileTypes:true})) {
   if(!child.isDirectory()||child.name==='.service-lasso-removed')continue;
   const dir=join(path,child.name);await mkdir(dir,{mode:0o700});
   await writeFile(join(dir,'service.json'),await readFile(join(catalog,child.name,'service.json')));
  }
 }
 const before=await snapshot(root);
 const cases=[
  ['target'],['target','--json'],['empty'],['empty','--json'],
  ['target','--core-services-root','empty'],['target','--core-services-root','empty','--json'],
  ['target','--core-services-root','empty','--core-services-root','services','--json'],
  ['target','--services-root','missing','--workspace-root','missing','--json'],
  ['target','--json','--json'],[join(root,'target'),'--core-services-root',join(root,'services')],
  ['target','--core-services-root'],['target','--core-services-root',''],
  ['target','--core-services-root','--json'],['target','--workspace-root',''],
  ['target','--services-root'],['target','--json=true'],['target','--'],['target','extra'],
  ['target','--port','1234'],[''],['--json'],[],['missing','--json'],
 ];
 let success=0,refusal=0;
 for(const tail of cases) {
  const args=['template','check-upgrade',...tail];
  const run=bin=>spawnSync(bin===native?bin:process.execPath,bin===native?args:[cli,...args],{
   cwd:root,env:{PATH:'',HOME:root,USERPROFILE:root,SERVICE_LASSO_SERVICES_ROOT:'must-not-select'},encoding:'utf8',timeout:30000,maxBuffer:4*1024*1024});
  const old=run(cli),now=run(native);
  assert(!old.error&&!now.error);
  assert.equal(now.status,old.status,JSON.stringify({args,old:old.stderr,now:now.stderr}));
  if(old.stdout) {
   assert.equal(now.stdout,old.stdout,JSON.stringify(args));success++;
  } else {assert.equal(now.stdout,'');refusal++;}
 }
 assert.deepEqual(await snapshot(root),before);
 assert.deepEqual([hash(await readFile(native)),hash(await readFile(cli))],pins);
 passed=true;
 console.log(JSON.stringify({classification:'generated-linux-template-command',cases:cases.length,success,refusal,nativeSha256:pins[0],referenceCliSha256:pins[1],sourceStateUnchanged:true,installedRouting:false,runtimeAdmission:false}));
} finally {
 if(passed)await rm(root,{recursive:true});else console.error('Retained controlled template command fixture',root);
}
