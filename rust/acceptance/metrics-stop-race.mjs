// Direct owner proof: exit is observed before a stop, without a supervisor tick.
import assert from 'node:assert/strict';
import { readFile, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { tmpdir } from 'node:os';
import { spawnSync } from 'node:child_process';
import { runSetupAcceptance } from './setup.mjs';
const [bin, prior]=process.argv.slice(2);
const result=await runSetupAcceptance(bin,{
 onCatalog:async({catalog})=>{const file=join(catalog,'demo/service.json');const manifest=JSON.parse(await readFile(file));manifest.args=['metrics-controlled'];await writeFile(file,JSON.stringify(manifest));},
 onStopped:async({root,catalog,brokerIdentity})=>{
  const p=spawnSync(join(bin,'examples/metrics-stop-race'),[root,catalog,join(bin,'lasso-process-custodian'),'enrolled'],{env:{PATH:'',TMPDIR:tmpdir(),...brokerIdentity},encoding:'utf8',timeout:30000});
  if(p.status!==0)console.error('stop-race owner failed:',p.stderr.trim());
  assert.equal(p.status,0);
  if(prior) {
   const legacy=spawnSync(join(bin,'examples/metrics-stop-race'),[root,catalog,join(prior,'lasso-process-custodian'),'enrolled'],{env:{PATH:'',TMPDIR:tmpdir(),LASSO_EXPECT_LEGACY_WITNESS:'1',...brokerIdentity},encoding:'utf8',timeout:30000});
   if(legacy.status!==0)console.error('legacy-witness owner failed:',legacy.stderr.trim());
   assert.equal(legacy.status,0);
  }
 },
});
console.log(JSON.stringify({suite:'metrics-stop-race',ok:result.ok,qualified:false,failures:result.failures})); process.exitCode=Number(!result.ok);
