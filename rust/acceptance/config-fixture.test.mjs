import test from 'node:test';
import assert from 'node:assert/strict';
import {spawn} from 'node:child_process';
import {mkdtemp,mkdir,readFile,stat} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {fileURLToPath} from 'node:url';
import {bounded} from './http-fixtures.mjs';

test('configuration startup failure retains its generated root and private diagnosis',async t=>{
 const proof=await mkdtemp(join(tmpdir(),'lasso-config-startup-proof-'));
 t.diagnostic('Owned controlled startup-fault proof: '+proof);
 let child,done,closed=false;
 const out=[],err=[];let bytes=0,overflow=false;
 const capture=(target,chunk)=>{bytes+=chunk.length;if(bytes>65536){overflow=true;child.kill('SIGKILL');}else target.push(chunk);};
 try{
  const bin=join(proof,'missing-bin'),temp=join(proof,'tmp'),home=join(proof,'home');
  for(const directory of [bin,temp,home])await mkdir(directory,{mode:0o700});
  const env={...Object.fromEntries(['SystemRoot','WINDIR'].filter(k=>process.env[k]).map(k=>[k,process.env[k]])),PATH:'',HOME:home,USERPROFILE:home,TMPDIR:temp,TEMP:temp,TMP:temp};
  child=spawn(process.execPath,[fileURLToPath(new URL('./config.mjs',import.meta.url)),bin],{env,stdio:['ignore','pipe','pipe']});
  child.on('error',()=>{});
  done=new Promise(resolve=>child.once('close',(code,signal)=>resolve({code,signal})));
  child.stdout?.on('data',chunk=>capture(out,chunk));
  child.stderr?.on('data',chunk=>capture(err,chunk));
  const result=await bounded(done,10000,null);closed=Boolean(result);
  assert.ok(result,'startup-fault controller deadline');assert.equal(result.signal,null);assert.equal(result.code,1);assert.equal(overflow,false);
  const receipt=JSON.parse(Buffer.concat(out).toString('utf8'));
  assert.equal(receipt.ok,false);assert.equal(receipt.fixtureDisposition,'retained');assert.ok(receipt.failures.includes('fixture-startup-or-execution'));
  const root=Buffer.concat(err).toString('utf8').match(/Retained configuration fixture pending successful teardown: ([^\r\n]+)/)?.[1];assert.ok(root,'retained ownership must be reported');
  assert.ok((await stat(root)).isDirectory());
  const diagnosis=join(root,'fixture-startup-or-execution.failure.private.log');assert.ok((await readFile(diagnosis,'utf8')).includes('AssertionError'));
  if(process.platform!=='win32'){assert.equal((await stat(root)).mode&0o777,0o700);assert.equal((await stat(diagnosis)).mode&0o777,0o600);}
  t.diagnostic('Verified retained controlled startup-failure fixture: '+root);
 }finally{
  if(child&&!closed){child.kill('SIGKILL');closed=Boolean(await bounded(done??Promise.resolve(null),2000,null));}
  if(child&&!closed){child.stdout?.destroy();child.stderr?.destroy();child.unref();}
  // This expected negative intentionally keeps its tiny generated evidence root.
  t.diagnostic('Retained owned startup-fault evidence: '+proof);
 }
});
