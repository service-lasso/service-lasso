import test from 'node:test';
import assert from 'node:assert/strict';
import {spawn} from 'node:child_process';
import {mkdtemp,readFile,rm,stat} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {fileURLToPath} from 'node:url';
import {bounded} from './http-fixtures.mjs';

test('configuration startup failure retains its generated root and private diagnosis',async t=>{
 const bin=await mkdtemp(join(tmpdir(),'lasso-config-missing-bin-'));
 const env={...Object.fromEntries(['SystemRoot','WINDIR'].filter(k=>process.env[k]).map(k=>[k,process.env[k]])),PATH:''};
 const child=spawn(process.execPath,[fileURLToPath(new URL('./config.mjs',import.meta.url)),bin],{env,stdio:['ignore','pipe','pipe']});
 child.on('error',()=>{});
 const done=new Promise(resolve=>child.once('close',(code,signal)=>resolve({code,signal})));
 let out='',err='',overflow=false,closed=false,complete=false;
 const capture=(kind,chunk)=>{if(out.length+err.length+chunk.length>65536){overflow=true;child.kill('SIGKILL');}else if(kind==='out')out+=chunk;else err+=chunk;};
 child.stdout.on('data',chunk=>capture('out',chunk));
 child.stderr.on('data',chunk=>capture('err',chunk));
 try{
  const result=await bounded(done,10000,null);closed=Boolean(result);
  assert.ok(result,'startup-fault controller deadline');assert.equal(result.signal,null);assert.equal(result.code,1);assert.equal(overflow,false);
  const receipt=JSON.parse(out);assert.equal(receipt.ok,false);assert.equal(receipt.fixtureDisposition,'retained');assert.ok(receipt.failures.includes('fixture-startup-or-execution'));
  const root=err.match(/Retained configuration fixture pending successful teardown: ([^\r\n]+)/)?.[1];assert.ok(root,'retained ownership must be reported');
  assert.ok((await stat(root)).isDirectory());
  const diagnosis=join(root,'fixture-startup-or-execution.failure.private.log');assert.ok((await readFile(diagnosis,'utf8')).includes('AssertionError'));
  if(process.platform!=='win32'){assert.equal((await stat(root)).mode&0o777,0o700);assert.equal((await stat(diagnosis)).mode&0o777,0o600);}
  t.diagnostic('Verified retained controlled startup-failure fixture: '+root);
  complete=true;
 }finally{
  if(!closed){child.kill('SIGKILL');closed=Boolean(await bounded(done,2000,null));}
  if(!closed){child.stdout.destroy();child.stderr.destroy();child.unref();}
  if(complete&&closed)await rm(bin,{recursive:true});
  else t.diagnostic('Retained incomplete startup-fault proof and empty binary root: '+bin);
 }
});
