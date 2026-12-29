import test from 'node:test';
import assert from 'node:assert/strict';
import path from 'node:path';
import {spawnSync} from 'node:child_process';
import {mkdtemp,rm,writeFile} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {pathToFileURL} from 'node:url';
import {fixtures} from './windows-query-suite-transform.mjs';

test('serial suite reporter emits only closed selected phases and totals',async()=>{
 const owned=await mkdtemp(path.join(tmpdir(),'lasso-suite-reporter-'));
 try{
  for(const [fixture,config] of Object.entries(fixtures)){
   const file=path.join(owned,fixture+'.mjs');
   await writeFile(file,`import test from 'node:test';test('other',()=>console.log('PRIVATE_SENTINEL'));test(${JSON.stringify(config.title)},()=>{console.log('PRIVATE_SENTINEL');if(process.env.FIXTURE_FAIL)throw new Error('PRIVATE_SENTINEL');});`);
   for(const mode of ['pass','fail','skip']){
    const failure=mode==='fail';
    if(mode==='skip')await writeFile(file,`import test from 'node:test';test('other',()=>{});test(${JSON.stringify(config.title)},{skip:true},()=>{});`);
    const env={...process.env,SERVICE_LASSO_QUALIFICATION_SUITE:fixture};delete env.NODE_TEST_CONTEXT;if(failure)env.FIXTURE_FAIL='1';else delete env.FIXTURE_FAIL;
    const result=spawnSync(process.execPath,['--test',`--test-reporter=${pathToFileURL(path.resolve('tests/windows-query-suite-reporter.mjs')).href}`,file],{env,encoding:'utf8',stdio:['ignore','pipe','ignore'],timeout:15000,maxBuffer:4096});
    assert.equal(result.status,failure?1:0);
    assert.deepEqual(result.stdout.trim().split('\n').map(JSON.parse),[{kind:'windows-query-suite-phase',fixture,phase:'selected_start'},{kind:'windows-query-suite-phase',fixture,phase:failure?'selected_fail':mode==='skip'?'selected_skip':'selected_pass'},{kind:'windows-query-suite-summary',fixture,passed:mode==='pass'?2:1,failed:failure?1:0,skipped:mode==='skip'?1:0}]);
   }
  }
 }finally{await rm(owned,{recursive:true,force:true});}
});
