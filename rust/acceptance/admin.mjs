// Full entry point uses catalog assets only. Staged builds never qualify a release.
import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {execFileSync} from 'node:child_process';
import {mkdtemp,readFile,rm} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {join,isAbsolute} from 'node:path';
import {fileURLToPath,pathToFileURL} from 'node:url';
import {ownedLifecycle,verifyLoginAudit} from './admin-lifecycle.mjs';
import {browserTrial} from './admin-browser.mjs';
import {runSetupAcceptance} from './setup.mjs';

const [bin,option,source,...extra]=process.argv.slice(2);
assert.ok(bin&&isAbsolute(bin)&&process.platform==='linux');
const staged=option==='--source';
assert.ok(extra.length===0&&(staged?source&&isAbsolute(source):option===undefined&&source===undefined));
const dir=await mkdtemp(join(tmpdir(),'lasso-admin-'));
const tool=join(dir,'node_modules/playwright');
const evidence={suite:'admin',staged,qualified:false,ok:false};
let stage='catalog',trial,prerequisite;
try{
  const catalog=join(dir,'package');
  evidence.catalog=JSON.parse(execFileSync('python3',['-B',fileURLToPath(new URL('./admin-catalog.py',import.meta.url)),catalog],
    {encoding:'utf8',timeout:150000}));
  stage='playwright-package';
  process.env.PLAYWRIGHT_BROWSERS_PATH=join(dir,'browsers');
  execFileSync('npm',['install','--prefix',dir,'--ignore-scripts','--no-audit','--no-fund','playwright@1.66.1'],{timeout:180000,stdio:'ignore'});
  stage='chromium-headless-shell';
  execFileSync(process.execPath,[join(tool,'cli.js'),'install','--only-shell','chromium'],{timeout:240000,stdio:'ignore'});
  const {chromium}=await import(pathToFileURL(join(tool,'index.mjs')));
  stage='proxy';
  const root=staged?source:catalog;
  const proxy=join(root,'runtime/server.js');
  const digest=async path=>createHash('sha256').update(await readFile(path)).digest('hex');
  evidence.proxy=await digest(proxy);
  const {startServiceAdminServer}=await import(pathToFileURL(proxy));
  const distDir=join(root,'dist');
  evidence.html=await digest(join(distDir,'index.html'));
  const journey=async populated=>{
    trial=browserTrial({chromium,startServiceAdminServer,distDir});
    stage='enrollment';
    let epoch, audit;
    const run=async args=>{
      stage='audit-before-login';
      const before=await args.readLoginAudit();
      if(audit)assert.deepEqual(before,audit,'login audit changed across restart');
      else assert.equal(before,null,'expected pristine login audit');
      stage='owned-lifecycle';
      epoch=await ownedLifecycle(args,epoch,populated,false,(step,result)=>{
        stage=step;
        if(result){
          const reason=result.body?.source?.reason;
          prerequisite={status:Number.isInteger(result.status)?result.status:null,
            reason:['producer_uninitialized','source_unavailable','projection_too_large'].includes(reason)?reason:'other'};
        }
      });
      stage='browser';
      await trial.exercise(args);
      stage='login-audit';
      const after=await args.readLoginAudit();
      verifyLoginAudit(before,after,Boolean(audit));
      audit=after;
      stage='post-login-metrics';
      epoch=await ownedLifecycle(args,epoch,populated,true,step=>{stage='post-login-'+step;});
      stage='enrollment';
    };
    const setup=await runSetupAcceptance(bin,{onInitialized:run,onRestart:run});
    if(!setup.ok&&stage==="enrollment"){
      const failure=setup.failures?.[0];
      if(["initialization","pinned-broker-acquisition","fresh-workspace-custody","fresh-http-readiness",
        "protected-broker-producer","genuine-private-probe-enrollment","broker-unavailability-and-restart"].includes(failure))
        stage=failure;
    }
    assert.ok(setup.ok&&setup.hooks.initialized&&setup.hooks.restart);
    return {...trial.receipt(),durableLoginAudit:true};
  };
  Object.assign(evidence,await journey(false));
  evidence.populated=await journey(true);
  stage='dashboard-completeness';
  assert.ok(evidence.complete,'fresh dashboard incomplete');
  assert.ok(evidence.populated.complete,'populated dashboard incomplete');
  assert.equal(await digest(proxy),evidence.proxy);
  assert.equal(await digest(join(distDir,'index.html')),evidence.html);
  stage='cleanup';
  await rm(dir,{recursive:true,force:true});
  evidence.qualified=!staged&&evidence.complete;
  evidence.ok=staged||evidence.qualified;
}catch{
  evidence.failed=stage;
  if(stage==='pristine-metrics'&&prerequisite)evidence.prerequisite=prerequisite;
  if(trial?.failure())evidence.browserFailure=trial.failure();
  if(trial?.retain())console.error("Unconfirmed Chromium shutdown, retained",dir);
  else try{await rm(dir,{recursive:true,force:true});}catch{console.error("Admin cleanup failed at",dir);}
}
console.log(JSON.stringify(evidence));
if(!evidence.ok)process.exitCode=1;
