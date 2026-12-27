// A zero Cargo exit also means that no test matched. Bind the actual harness output.
import assert from 'node:assert/strict';

export function observedRustCases(output, required) {
  const lines = output.split(/\r?\n/);
  return required.map(name => {
    const matching = lines.filter(line => line.startsWith('test ' + name + ' ... '));
    assert.deepEqual(matching, ['test ' + name + ' ... ok'], 'missing or ambiguous Rust case: ' + name);
    return name;
  });
}

export function observedSdkCases(cases) {
  assert.ok(Array.isArray(cases), 'missing guarded SDK receipt');
  const observed = [...cases].sort();
  assert.deepEqual(observed, ['cancel-check', 'cancel-download', 'install-replay', 'owner-loss', 'setup-status-replay']);
  return observed;
}
