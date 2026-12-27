import assert from 'node:assert/strict';
import test from 'node:test';
import {observedRustCases, observedSdkCases} from './operation-evidence.mjs';

test('only unambiguous named Rust passes count', () => {
  const passed = 'test archive ... ok';
  assert.deepEqual(observedRustCases(passed + '\r\n', ['archive']), ['archive']);
  for (const output of ['', 'test result: ok. 0 passed', 'test archive_other ... ok',
    'test archive ... ignored', passed + '\n' + passed, passed + '\ntest archive ... FAILED']) {
    assert.throws(() => observedRustCases(output, ['archive']));
  }
});
test('missing, duplicate and unsupported SDK receipts fail closed', () => {
  const all = ['owner-loss', 'cancel-check', 'cancel-download', 'install-replay', 'setup-status-replay'];
  assert.deepEqual(observedSdkCases(all), [...all].sort());
  for (const cases of [undefined, {}, [], all.slice(0,-1), all.slice(1), [...all, all[0]], [...all.slice(1), 'unknown']]) {
    assert.throws(() => observedSdkCases(cases));
  }
});
