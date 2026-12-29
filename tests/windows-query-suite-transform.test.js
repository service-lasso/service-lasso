import test from 'node:test';
import assert from 'node:assert/strict';
import {readFile} from 'node:fs/promises';
import {gateRestartFixture,gateOpen,gateClose} from './windows-query-suite-transform.mjs';
test('suite observer gate preserves every original fixture statement',async()=>{
 const source=await readFile('tests/process-ownership.test.js','utf8'),transformed=gateRestartFixture(source);
 assert.equal(transformed.split(gateOpen).length,2);assert.equal(transformed.split(gateClose).length,2);
 assert.equal(transformed.replace(gateOpen,'').replace(gateClose,''),source);
 assert.throws(()=>gateRestartFixture(source.replace('API restart persists stopped state when ordinary replacement enrollment fails','changed fixture')),/Unexpected suite fixture boundaries/);
});
