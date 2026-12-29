import test from 'node:test';
import assert from 'node:assert/strict';
import {readFile} from 'node:fs/promises';
import {instrumentFailureOnly,failureInsertion,selftestInsertion} from './windows-query-native-transform.mjs';
test('failure-only native transform preserves every original statement',async()=>{
 const original=await readFile('src/runtime/process/windows-process-inspector.cs','utf8');
 for(const newline of ['\n','\r\n']){
  const source=original.replace(/\r?\n/g,newline),changed=instrumentFailureOnly(source),failure=failureInsertion.replaceAll('\n',newline),selftest=selftestInsertion.replaceAll('\n',newline);
  assert.equal(changed.split(failure).length,2);assert.equal(changed.split(selftest).length,2);
  assert.equal(changed.replace(failure,'').replace(selftest,''),source);
 }
 assert.throws(()=>instrumentFailureOnly(original.replace('catch (InvalidOperationException)','catch (Exception)')),/Unexpected native inspector boundaries/);
});
