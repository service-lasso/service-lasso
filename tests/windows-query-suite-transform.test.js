import test from 'node:test';
import assert from 'node:assert/strict';
import {readFile} from 'node:fs/promises';
import {fixtures,gateFixture,gateOpen,gateClose} from './windows-query-suite-transform.mjs';
test('suite observer gate preserves every original fixture statement',async()=>{
 for(const [fixture,config] of Object.entries(fixtures)){
  const original=await readFile(config.file,'utf8');
  for(const newline of ['\n','\r\n']){
   const source=original.replace(/\r?\n/g,newline),transformed=gateFixture(source,fixture),open=gateOpen.replaceAll('\n',newline),close=gateClose.replaceAll('\n',newline);
   assert.equal(transformed.split(open).length,2);assert.equal(transformed.split(close).length,2);assert.equal(transformed.replace(open,'').replace(close,''),source);
  }
  assert.throws(()=>gateFixture(original.replace(config.title,'changed fixture'),fixture),/Unexpected suite fixture boundaries/);
 }
});
