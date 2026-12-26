// Development proof against the unchanged built TypeScript implementation.
import assert from 'node:assert/strict';
import { mkdtemp, mkdir, writeFile, stat, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import { readOperatorV2Logs } from '../../../dist/runtime/operator/v2-logs.js';
import { getServiceRuntimeLogPaths } from '../../../dist/runtime/operator/logs.js';
const root=await mkdtemp(path.join(tmpdir(),'lasso2215-'));
const serviceRoot=path.join(root,'demo');
const nowMs=1_800_000_000_000;
const originalNow=Date.now; Date.now=()=>nowMs;
let count=0;
try {
  const location=getServiceRuntimeLogPaths(serviceRoot,'run').logPath;
  await mkdir(path.dirname(location),{recursive:true});
  const scenarios=[
    Array.from({length:60},(_,i)=>JSON.stringify({capturedAt:'2026-12-23T00:00:00.000Z',level:i%2?'stderr':'stdout',message:`line ${i} token=hidden ${serviceRoot} ${root}/file`})).join('\n')+'\n',
    'bad\n'+JSON.stringify({capturedAt:'2026-12-23T00:00:00.000Z',level:'stdout',message:'🦀'.repeat(1100)+' Bearer abcdefghijklmnop'})+'\n{"unfinished',
    'bad\n', '', '\ufeff\n', '\u0085\n',
    JSON.stringify({capturedAt:'2026-12-23T00:00:00.000Z',level:'stdout',message:'Bearer\tSYNTHETIC_TOKEN_123456'})+'\n',
    JSON.stringify({capturedAt:'2026-12-31T23:59:60.000Z',level:'stdout',message:'invalid leap second'})+'\n',
    JSON.stringify({capturedAt:'2026-02-30T00:00:00.000Z',level:'stdout',message:'invalid'})+'\n'
  ];
  for(const text of scenarios) {
    await writeFile(location,text);
    const info=await stat(location);
    const bytes=Buffer.from(text);
    for(const query of [[],[['stream','stdout']], [['stream','stderr'],['limit','2']], [['search','hidden']], [['search','REDACTED']], [['limit','0']], [['stream','declared']], [['x','/private']]]) {
      let expected;
      try { expected=await readOperatorV2Logs({manifest:{id:'demo'},serviceRoot},'run','gen',new URLSearchParams(query),root); }
      catch(e) { expected={error:{code:e.code,status:e.statusCode,message:e.message}}; }
      const input={serviceId:'demo',runId:'run',generationId:'gen',serviceRoot,workspaceRoot:root,query,nowMs,bytes:bytes.toString('base64'),fileSize:bytes.length,offset:0,sourceIdentity:`${info.dev}:${info.ino}`};
      const result=spawnSync('cargo',['run','--quiet','--locked','--manifest-path','rust/operator-logs/Cargo.toml','--example','project'],{input:JSON.stringify(input),encoding:'utf8'});
      assert.equal(result.status,0,result.stderr);
      const actual=JSON.parse(result.stdout);
      assert.deepEqual(actual,expected,`scenario ${count}`); count++;
    }
  }
  console.log(`${count} complete TypeScript/native wire page comparisons passed`);
} finally { Date.now=originalNow; await rm(root,{recursive:true,force:true}); }
