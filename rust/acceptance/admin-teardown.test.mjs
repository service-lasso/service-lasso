import test from 'node:test';
import assert from 'node:assert/strict';
import {spawn} from 'node:child_process';
import {once,EventEmitter} from 'node:events';
import {stopBrowser,dashboardEvidence,requireCompleteTrials} from './admin-browser.mjs';

test('graceful timeout terminates only the owned process and confirms exit',async()=>{
  const child=spawn(process.execPath,['-e','setInterval(()=>{},1000)'],{stdio:'ignore'});
  await once(child,'spawn');
  try{
    const result=await stopBrowser({
      process:()=>child,close:()=>new Promise(()=>{}),
      kill:async()=>{child.kill('SIGKILL');},
    },20,2000);
    assert.equal(result,'forced');
    assert.equal(child.signalCode,'SIGKILL');
  }finally{if(child.signalCode===null&&child.exitCode===null)child.kill('SIGKILL');}
});
test('unconfirmed shutdown requires retention even when kill resolves',async()=>{
  const child=new EventEmitter();
  const keepAlive=setTimeout(()=>{},1000);
  try{
    assert.equal(await stopBrowser({process:()=>child,close:async()=>{},kill:async()=>{}},20,20),'unconfirmed');
  }finally{clearTimeout(keepAlive);}
});
test('dashboard receipt requires every named route and excludes unrelated data',()=>{
  const empty=dashboardEvidence(new Map());
  assert.equal(empty.gaps.length,10);
  const rows=new Map(empty.endpoints.map(({path})=>[path,200]));
  assert.equal(rows.size,10);
  assert.deepEqual(dashboardEvidence(rows).gaps,[]);
  rows.set('/api/metrics',503);
  rows.set('/api/dashboard','private');
  rows.set('/unrelated-private',200);
  const receipt=dashboardEvidence(rows);
  assert.deepEqual(receipt.gaps,[{path:'/api/dashboard',status:null},{path:'/api/metrics',status:503}]);
  assert.ok(!JSON.stringify(receipt).includes('private'));
});

test('fresh and populated dashboards must independently be complete',()=>{
  requireCompleteTrials({complete:true},{complete:true});
  assert.throws(()=>requireCompleteTrials({complete:false},{complete:true}),/fresh dashboard incomplete/);
  assert.throws(()=>requireCompleteTrials({complete:true},{complete:false}),/populated dashboard incomplete/);
});
