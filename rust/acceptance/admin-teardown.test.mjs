import test from 'node:test';
import assert from 'node:assert/strict';
import {spawn} from 'node:child_process';
import {once,EventEmitter} from 'node:events';
import {stopBrowser} from './admin-browser.mjs';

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
