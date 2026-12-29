import test from 'node:test';
import assert from 'node:assert/strict';
import path from 'node:path';
import {spawnSync} from 'node:child_process';
import {mkdtemp,rm,writeFile} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {pathToFileURL} from 'node:url';

test('nested original-caller reporter emits only a closed selected outcome',async()=>{
 const owned=await mkdtemp(path.join(tmpdir(),'lasso-reporter-check-'));
 try{
  const fixture=path.join(owned,'fixture.mjs');
  await writeFile(fixture,"import test from 'node:test'; test('start does not restart dependencies that are already running',()=>{ console.log('PRIVATE_SENTINEL'); if(process.env.FIXTURE_FAIL) throw new Error('PRIVATE_SENTINEL'); });");
  for(const failure of [false,true]){
   const env={...process.env,SERVICE_LASSO_QUALIFICATION_CALLER:'dependency-provider'};delete env.NODE_TEST_CONTEXT;if(failure)env.FIXTURE_FAIL='1';else delete env.FIXTURE_FAIL;
   const result=spawnSync(process.execPath,['--test',`--test-reporter=${pathToFileURL(path.resolve('tests/windows-original-caller-reporter.mjs')).href}`,'--test-name-pattern=^start does not restart dependencies that are already running$',fixture],{env,encoding:'utf8',stdio:['ignore','pipe','ignore'],timeout:15000,maxBuffer:4096});
   assert.equal(result.status,failure?1:0);assert.equal(result.stdout.trim(),JSON.stringify({kind:'original-caller-outcome',caller:'dependency-provider',outcome:failure?'failed':'passed'}));
  }
 }finally{await rm(owned,{recursive:true,force:true});}
});
