import test from 'node:test';
import assert from 'node:assert/strict';
import {readFile} from 'node:fs/promises';
import {gateRestartFixture,gateOpen,gateClose} from './windows-query-suite-transform.mjs';
test('suite observer gate preserves every original fixture statement',async()=>{
 const original=await readFile('tests/process-ownership.test.js','utf8');
 for(const newline of ['\n','\r\n']){
  const source=original.replace(/\r?\n/g,newline),transformed=gateRestartFixture(source),open=gateOpen.replaceAll('\n',newline),close=gateClose.replaceAll('\n',newline);
  assert.equal(transformed.split(open).length,2);assert.equal(transformed.split(close).length,2);
  assert.equal(transformed.replace(open,'').replace(close,''),source);
 }
 const source=original;
 assert.throws(()=>gateRestartFixture(source.replace('API restart persists stopped state when ordinary replacement enrollment fails','changed fixture')),/Unexpected suite fixture boundaries/);
});
