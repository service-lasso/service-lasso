import test from 'node:test';
import assert from 'node:assert/strict';
import path from 'node:path';
import {spawnSync} from 'node:child_process';
import {mkdtemp,rm,writeFile} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {pathToFileURL} from 'node:url';

test('serial suite reporter emits only closed selected phases and totals',async()=>{
 const owned=await mkdtemp(path.join(tmpdir(),'lasso-suite-reporter-'));
 try{
  const fixture=path.join(owned,'fixture.mjs');
  await writeFile(fixture,"import test from 'node:test';test('other',()=>console.log('PRIVATE_SENTINEL'));test('start blocks on a failed required healthchecks item and names the check id',()=>{console.log('PRIVATE_SENTINEL');if(process.env.FIXTURE_FAIL)throw new Error('PRIVATE_SENTINEL');});");
  for(const failure of [false,true]){
   const env={...process.env,SERVICE_LASSO_QUALIFICATION_SUITE:'health'};delete env.NODE_TEST_CONTEXT;if(failure)env.FIXTURE_FAIL='1';else delete env.FIXTURE_FAIL;
   const result=spawnSync(process.execPath,['--test',`--test-reporter=${pathToFileURL(path.resolve('tests/windows-query-suite-reporter.mjs')).href}`,fixture],{env,encoding:'utf8',stdio:['ignore','pipe','ignore'],timeout:15000,maxBuffer:4096});
   assert.equal(result.status,failure?1:0);
   assert.deepEqual(result.stdout.trim().split('\n').map(JSON.parse),[{kind:'windows-query-suite-phase',fixture:'health',phase:'selected_start'},{kind:'windows-query-suite-phase',fixture:'health',phase:failure?'selected_fail':'selected_pass'},{kind:'windows-query-suite-summary',fixture:'health',passed:failure?1:2,failed:failure?1:0}]);
  }
 }finally{await rm(owned,{recursive:true,force:true});}
});
